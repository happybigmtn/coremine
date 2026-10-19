/* The reference miner: one delay computation for one recipient on one processor core.
 *
 * Given a seed, a mining epoch number, a recipient address and the fixed values of a mine, it computes the base,
 * runs the delay computation while saving intermediate values to disk, forms the commitment with a relay tip and
 * a payee, and builds the proof from the saved values. It reads no chain, loads no key and sends nothing. The
 * constructions are those of docs/specs/prrp/token-and-mining.md, sections 2 and 3.4 to 3.6, byte for byte as
 * described in docs/specs/perp-mining-vectors/README.md. It prints one JSON object per step; README.md beside the
 * Makefile lists the steps and their fields.
 *
 * What it withholds. Whoever holds the result y or the work fingerprint w before the commitment deadline can
 * record a second commitment that pays itself the whole reward. Until release_rule() below allows it, nothing this
 * program prints is computed from the result except the commitment c: not y, not w, not the prime, the hint or
 * the proof value, and no saved value. Every place that prints one of them is below the call of release_rule() in
 * run(). The rules about time that the later miner tickets call (release_rule, wait_seconds, send_proof_now) and
 * the tip arithmetic (default_tip, break_even_count) are pure functions with a command each.
 *
 * `benchmark` measures this machine on the complete sustained job on one processor core: one delay computation
 * with its values saved, while a second thread on the same core proves the one before. Its verdict is against
 * a floor given as arguments (benchmark_verdict, a pure function with the command `benchmark-rule`). It works on
 * a statement of its own, releases nothing and prints no value.
 *
 * Research code. It does not run in constant time, and a passing check authorizes no deployment or signing.
 */
#define _GNU_SOURCE                     /* sched_setaffinity and sched_getcpu: the benchmark keeps to one core */
#define _DARWIN_C_SOURCE                /* the same declarations as on Linux where the system is macOS */
#include <errno.h>
#include <fcntl.h>
#include <gmp.h>
#include <inttypes.h>
#include <pthread.h>
#include <sched.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#if defined(__x86_64__)
#include <cpuid.h>
#endif

#if GMP_LIMB_BITS != 64 || GMP_NAIL_BITS != 0
#error "this program is written for 64-bit limbs"
#endif

#define VALUE_BYTES 256                 /* a value modulo N: 2,048 bits */
#define NL (VALUE_BYTES / 8)            /* its limbs */
#define BASE_BLOCKS 9
#define MAX_HINT 0xFFFF
#define VERSION "0.3.0"
#define MAX_ENDPOINTS 16
#define DEFAULT_PROOF_MARGIN 900        /* seconds, until measured per chain */
#define DEFAULT_LEAST_WAIT 0            /* seconds: HyperEVM's setting */
#define DEFAULT_MOST_WAIT 30
#define DEFAULT_SPACING 2400            /* provisional, and so is the digit width: see README.md */
#define DEFAULT_DIGIT_BITS 12
#define DEFAULT_REPORT_EVERY (1 << 24)
#define DEFAULT_WINDOW 3600             /* seconds: the work window of the specification */
#define DEFAULT_ROUNDS 64               /* the benchmark's, when none is given: the specification's provisional R */
#define PROBE_SQUARINGS (1 << 16)       /* squared before a benchmark of a stated duration, to choose its length */

/* ------------------------------------------------------------------ output */

static void emit(const char *format, ...) {
    va_list arguments;
    va_start(arguments, format);
    vprintf(format, arguments);
    va_end(arguments);
    putchar('\n');
    fflush(stdout);
}

/* A request this program cannot serve as stated: exit status 2. */
static void print_json_text(const char *text) {
    putchar('"');
    for (; *text; text++) {
        unsigned char c = (unsigned char)*text;
        if (c == '"' || c == '\\') printf("\\%c", c);
        else if (c < 0x20) printf("\\u%04x", c);
        else putchar(c);
    }
    putchar('"');
}

static void refuse(const char *code, const char *field, const char *detail) {
    printf("{\"step\":\"refused\",\"code\":\"%s\",\"field\":", code);
    print_json_text(field);
    emit(",\"detail\":\"%s\"}", detail);
    exit(2);
}

/* Something went wrong on this machine (a file, memory): exit status 1. */
static void fail(const char *what) {
    emit("{\"step\":\"failed\",\"what\":\"%s\",\"detail\":\"%s\"}", what, strerror(errno));
    exit(1);
}

static const char *hex(const uint8_t *bytes, size_t length, char *out) {
    static const char digits[] = "0123456789abcdef";
    out[0] = '0'; out[1] = 'x';
    for (size_t i = 0; i < length; i++) {
        out[2 + 2 * i] = digits[bytes[i] >> 4];
        out[3 + 2 * i] = digits[bytes[i] & 15];
    }
    out[2 + 2 * length] = 0;
    return out;
}

/* ------------------------------------------------------------------ Keccak-256 */

static const uint64_t ROUND_CONSTANTS[24] = {
    0x0000000000000001ULL, 0x0000000000008082ULL, 0x800000000000808aULL, 0x8000000080008000ULL,
    0x000000000000808bULL, 0x0000000080000001ULL, 0x8000000080008081ULL, 0x8000000000008009ULL,
    0x000000000000008aULL, 0x0000000000000088ULL, 0x0000000080008009ULL, 0x000000008000000aULL,
    0x000000008000808bULL, 0x800000000000008bULL, 0x8000000000008089ULL, 0x8000000000008003ULL,
    0x8000000000008002ULL, 0x8000000000000080ULL, 0x000000000000800aULL, 0x800000008000000aULL,
    0x8000000080008081ULL, 0x8000000000008080ULL, 0x0000000080000001ULL, 0x8000000080008008ULL};
static const int ROTATIONS[24] = {1,  3,  6,  10, 15, 21, 28, 36, 45, 55, 2,  14,
                                  27, 41, 56, 8,  25, 43, 62, 18, 39, 61, 20, 44};
static const int LANES[24] = {10, 7, 11, 17, 18, 3, 5, 16, 8, 21, 24, 4, 15, 23, 19, 13, 12, 2, 20, 14, 22, 9, 6, 1};

static uint64_t rotate(uint64_t x, int by) { return x << by | x >> (64 - by); }

static void permute(uint64_t s[25]) {
    for (int round = 0; round < 24; round++) {
        uint64_t c[5], t;
        for (int i = 0; i < 5; i++) c[i] = s[i] ^ s[i + 5] ^ s[i + 10] ^ s[i + 15] ^ s[i + 20];
        for (int i = 0; i < 5; i++) {
            t = c[(i + 4) % 5] ^ rotate(c[(i + 1) % 5], 1);
            for (int j = 0; j < 25; j += 5) s[j + i] ^= t;
        }
        t = s[1];
        for (int i = 0; i < 24; i++) {
            uint64_t held = s[LANES[i]];
            s[LANES[i]] = rotate(t, ROTATIONS[i]);
            t = held;
        }
        for (int j = 0; j < 25; j += 5) {
            for (int i = 0; i < 5; i++) c[i] = s[j + i];
            for (int i = 0; i < 5; i++) s[j + i] ^= ~c[(i + 1) % 5] & c[(i + 2) % 5];
        }
        s[0] ^= ROUND_CONSTANTS[round];
    }
}

/* Keccak-256 as the EVM computes it (padding byte 0x01), not SHA3-256. Lanes are little-endian. */
static void keccak(const uint8_t *data, size_t length, uint8_t out[32]) {
    enum { RATE = 136 };
    uint64_t s[25] = {0};
    uint8_t block[RATE];
    for (;; data += RATE, length -= RATE) {
        size_t take = length < RATE ? length : RATE;
        memcpy(block, data, take);
        if (take < RATE) {
            memset(block + take, 0, RATE - take);
            block[take] ^= 0x01;
            block[RATE - 1] ^= 0x80;
        }
        for (int i = 0; i < RATE / 8; i++) {
            uint64_t lane = 0;
            for (int b = 7; b >= 0; b--) lane = lane << 8 | block[8 * i + b];
            s[i] ^= lane;
        }
        permute(s);
        if (take < RATE) break;
    }
    for (int i = 0; i < 32; i++) out[i] = (uint8_t)(s[i / 8] >> (8 * (i % 8)));
}

/* ------------------------------------------------------------------ byte strings for hashing */

typedef struct { uint8_t bytes[1024]; size_t length; } Buffer;

static void put(Buffer *buffer, const void *bytes, size_t length) {
    if (buffer->length > sizeof buffer->bytes || length > sizeof buffer->bytes - buffer->length)
        refuse("invalid_field", "hash_input", "transcript exceeds the bounded hash buffer");
    memcpy(buffer->bytes + buffer->length, bytes, length);
    buffer->length += length;
}

/* A whole number in a hash: 32 bytes, most significant byte first. */
static void put_word(Buffer *buffer, uint64_t number) {
    uint8_t word[32] = {0};
    for (int i = 0; i < 8; i++) word[31 - i] = (uint8_t)(number >> (8 * i));
    put(buffer, word, 32);
}

static void mpz_to_bytes(const mpz_t number, uint8_t *out, size_t width) {
    size_t used = (mpz_sizeinbase(number, 2) + 7) / 8;
    memset(out, 0, width);
    if (mpz_sgn(number) != 0) mpz_export(out + width - used, NULL, 1, 1, 1, 0, number);
}

static void mpz_from_bytes(mpz_t number, const uint8_t *bytes, size_t width) {
    mpz_import(number, width, 1, 1, 1, 0, bytes);
}

/* ------------------------------------------------------------------ the statement */

typedef struct {
    uint64_t chain_id, epoch, squarings, rounds;      /* squarings is T, rounds is R */
    uint8_t mine[20], recipient[32], seed[32], modulus_id[32];
    uint8_t genesis[32], program[32], currency[32];
    int native_solana;
    mpz_t modulus, half;
    uint64_t spacing, digit_bits, report_every, hint_from;
    const char *directory;
    mpz_t tip, budget;                                /* token base units; the budget only if it was given */
    uint8_t payee[20];                            /* unchanged EVM/legacy option */
    uint8_t native_payee[32];
    int native_payee_present;
    int has_budget;
} Statement;

/* What one endpoint says of the boundary block. The fourth number is its latest height for a
 * depth rule, or the actual canonical tag-certified height for an explicitly tagged report.
 * The chain-facing caller checks canonical hashes; this arithmetic worker reads no endpoint. */
typedef struct {
    uint64_t number, timestamp, latest;
    uint8_t hash[32];
    int tagged;                                     /* latest is instead the certified tag's height */
} BlockReport;

/* What the caller read from the chain for the release rule. This program reads no chain itself. */
typedef struct {
    uint64_t deadline, settled_blocks;                /* the commitment deadline; blocks that make one settled */
    int has_deadline, has_settled_blocks, trusted;    /* trusted: the user marked the single endpoint as trusted */
    const char *settled_tag;                         /* mutually exclusive with a fixed block depth */
    BlockReport reports[MAX_ENDPOINTS];
    size_t count;
} ChainWord;

static void put_tag(Buffer *buffer, const Statement *st, const char *label) {
    if (st->native_solana) {
        const char *native_label = !strcmp(label, "PERP-base") ? "Coremine-solana-base-v1"
            : !strcmp(label, "PERP-commit") ? "Coremine-solana-work-v1"
            : !strcmp(label, "PERP-prime") ? "Coremine-solana-prime-v1" : NULL;
        if (!native_label) refuse("invalid_field", "domain", "unknown native transcript label");
        put(buffer, native_label, strlen(native_label));
        put(buffer, st->genesis, 32);
        put(buffer, st->program, 32);
        put(buffer, st->currency, 32);
    } else {
        put(buffer, label, strlen(label));
        put_word(buffer, st->chain_id);
        put(buffer, st->mine, 20);
    }
}

static void canonical(mpz_t number, const Statement *st) {
    mpz_mod(number, number, st->modulus);
    if (mpz_cmp(number, st->half) > 0) mpz_sub(number, st->modulus, number);
}

/* h = hash("PERP-base" | chain | mine | modulus identifier | n | seed | T | r); nine blocks hash(h | i);
 * g = canonical form of the square of their 288 bytes reduced modulo N. */
static void compute_base(const Statement *st, uint8_t h[32], mpz_t g) {
    Buffer input = {.length = 0}, block = {.length = 0};
    uint8_t wide[32 * BASE_BLOCKS];
    put_tag(&input, st, "PERP-base");
    put(&input, st->modulus_id, 32);
    put_word(&input, st->epoch);
    put(&input, st->seed, 32);
    put_word(&input, st->squarings);
    put(&input, st->recipient, st->native_solana ? 32 : 20);
    keccak(input.bytes, input.length, h);
    for (uint64_t i = 0; i < BASE_BLOCKS; i++) {
        block.length = 0;
        put(&block, h, 32);
        put_word(&block, i);
        keccak(block.bytes, block.length, wide + 32 * i);
    }
    mpz_from_bytes(g, wide, sizeof wide);
    mpz_mod(g, g, st->modulus);
    mpz_mul(g, g, g);
    canonical(g, st);
    if (mpz_cmp_ui(g, 1) <= 0) refuse("base_zero_or_one", "seed", "the base of this computation is 0 or 1");
}

/* The work fingerprint: w = hash("PERP-commit" | chain | mine | n | r | y), y canonical in its 256 bytes.
 * Never printed before release_rule() allows it: w is a hash of public values and y. */
static void compute_fingerprint(const Statement *st, const mpz_t y, uint8_t w[32]) {
    Buffer input = {.length = 0};
    uint8_t bytes[VALUE_BYTES];
    put_tag(&input, st, "PERP-commit");
    put_word(&input, st->epoch);
    put(&input, st->recipient, st->native_solana ? 32 : 20);
    mpz_to_bytes(y, bytes, VALUE_BYTES);
    put(&input, bytes, VALUE_BYTES);
    keccak(input.bytes, input.length, w);
}

/* The commitment: c = hash("PRRP-tip" | w | tip | payee), 8 + 32 + 32 + 20 = 92 bytes hashed. The only value
 * derived from the result that leaves the machine before the commitment deadline. */
static void compute_commitment(const uint8_t w[32], const mpz_t tip, const uint8_t payee[20], uint8_t c[32]) {
    Buffer input = {.length = 0};
    uint8_t word[32];
    put(&input, "PRRP-tip", 8);
    put(&input, w, 32);
    mpz_to_bytes(tip, word, 32);
    put(&input, word, 32);
    put(&input, payee, 20);
    keccak(input.bytes, input.length, c);
}

/* ------------------------------------------------------------------ the tip
 *
 * Amounts are token base units and are divided once, rounding down. */

/* The largest tip the program offers by default: floor(budget / (2 * max(1000, m))), with m the largest count of
 * verified claims in any of the last 24 final epochs, zero when there are none. */
static void default_tip(mpz_t tip, const mpz_t budget, uint64_t largest_count) {
    mpz_t divisor;
    mpz_init_set_ui(divisor, largest_count > 1000 ? largest_count : 1000);
    mpz_mul_2exp(divisor, divisor, 1);
    mpz_fdiv_q(tip, budget, divisor);
    mpz_clear(divisor);
}

/* The smallest count of verified claims at which the tip takes the whole reward: floor(budget / (tip + 1)) + 1.
 * A tip of zero has none; the return value is 0 then and `count` is left alone. */
static int break_even_count(mpz_t count, const mpz_t budget, const mpz_t tip) {
    mpz_t divisor;
    if (mpz_sgn(tip) == 0) return 0;
    mpz_init(divisor);
    mpz_add_ui(divisor, tip, 1);
    mpz_fdiv_q(count, budget, divisor);
    mpz_add_ui(count, count, 1);
    mpz_clear(divisor);
    return 1;
}

/* ------------------------------------------------------------------ the rules about time
 *
 * Pure functions: each answers from its arguments alone. No clock and no chain is read here. */

typedef struct {
    const char *code, *field, *detail, *try_again;
} Withheld;

static const Withheld NO_BOUNDARY_BLOCK = {
    "no_boundary_block", "boundary-report", "no endpoint has reported a block for the commitment deadline",
    "next_block"};
static const Withheld ENDPOINT_NOT_TRUSTED = {
    "endpoint_not_trusted", "trusted-endpoint",
    "one endpoint reported and it is not marked as trusted: add a second endpoint or mark this one",
    "when_endpoints_change"};
static const Withheld ENDPOINTS_DISAGREE = {
    "endpoints_disagree", "boundary-report",
    "the endpoints do not report the same number, hash and timestamp for the boundary block", "next_block"};
static const Withheld DEADLINE_NOT_REACHED = {
    "deadline_not_reached", "boundary-report",
    "the timestamp of the reported block is before the commitment deadline", "next_block"};
static const Withheld BOUNDARY_NOT_SETTLED = {
    "boundary_not_settled", "boundary-report",
    "the boundary block is not settled on every endpoint by the setting passed in", "next_block"};
static const Withheld CLOCK_BEHIND = {
    "clock_behind", "commit-deadline",
    "the clock of this machine reads before the commitment deadline; the program waits for its own clock",
    "when_clock_reaches_deadline"};

/* The release rule. The result and the proof may leave the machine only when all of these hold: the boundary
 * block's timestamp is at or after the commitment deadline; that block is settled, which here means that at least
 * `settled_blocks` blocks, itself included, stand on it at each endpoint, or each explicitly reported tag
 * certifies a height at least as high as the boundary; every endpoint reports the same number,
 * hash and timestamp for it, or there is one endpoint and the user marked it as trusted; and the machine's own
 * clock reads at or after the deadline. Returns NULL for "release", or the first condition that failed. */
static const Withheld *release_rule(uint64_t deadline, uint64_t clock, uint64_t settled_blocks,
                                    const char *settled_tag, int trusted,
                                    const BlockReport *reports, size_t count) {
    if (count == 0) return &NO_BOUNDARY_BLOCK;
    if (count == 1 && !trusted) return &ENDPOINT_NOT_TRUSTED;
    for (size_t i = 1; i < count; i++)
        if (reports[i].number != reports[0].number || reports[i].timestamp != reports[0].timestamp ||
            memcmp(reports[i].hash, reports[0].hash, 32) != 0)
            return &ENDPOINTS_DISAGREE;
    if (reports[0].timestamp < deadline) return &DEADLINE_NOT_REACHED;
    for (size_t i = 0; i < count; i++)
        if (reports[i].latest < reports[i].number ||
            (!settled_tag && reports[i].latest - reports[i].number + 1 < settled_blocks))
            return &BOUNDARY_NOT_SETTLED;
    if (clock < deadline) return &CLOCK_BEHIND;
    return NULL;
}

/* The wait rule: the seconds a miner waits before it starts an epoch or fixes a seed that nobody else has.
 * hash(recipient | epoch number), the recipient as its 20 bytes and the epoch as a 32-byte number, read as one
 * 256-bit number and reduced into least ... most, both included. The same for the same recipient and epoch, and
 * spread over the range across recipients, so that miners do not all send at once. */
static uint64_t wait_seconds(const uint8_t recipient[20], uint64_t epoch, uint64_t least, uint64_t most) {
    Buffer input = {.length = 0};
    uint8_t digest[32];
    mpz_t number;
    put(&input, recipient, 20);
    put_word(&input, epoch);
    keccak(input.bytes, input.length, digest);
    mpz_init(number);
    mpz_from_bytes(number, digest, 32);
    uint64_t wait = least + mpz_fdiv_ui(number, most - least + 1);
    mpz_clear(number);
    return wait;
}

/* The proof-margin rule: a ready proof is sent at once, in a transaction of its own, when the time left before
 * its proof deadline is at or below the proof margin. */
static int send_proof_now(int64_t seconds_left, uint64_t margin) {
    return seconds_left <= 0 || (uint64_t)seconds_left <= margin;
}

/* ------------------------------------------------------------------ arithmetic modulo N on fixed-width values */

typedef mp_limb_t Value[NL];            /* least significant limb first, always below N */
static mp_limb_t MODULUS[NL];
static mp_limb_t RADIX_SQUARED[NL];     /* 2^(2 * 2048) modulo N */
static mp_limb_t MINUS_INVERSE;         /* -1 / N modulo 2^64 */

static void value_from_mpz(Value out, const mpz_t number);

/* The arithmetic path of the delay computation. Every path squares in Montgomery form and gives the same numbers.
 *
 * A build from the Makefile has one: GMP's limb routines (mpn_sqr, mpn_addmul_1). The published builds
 * (build_artifacts.py defines COREMINE_MONTGOMERY_ASSEMBLY and links OpenSSL's crypto/bn/asm) add OpenSSL's Montgomery
 * multiplication in assembly and use it: on Intel and AMD processors the routine written for MULX and ADX where
 * the processor has both and the one for the plain multiply instruction where it has not, on ARM the armv8
 * routine. None uses vector instructions, and there is no path for AVX-512 IFMA: a processor that has it runs the
 * path of one that has not. PERP_MINER_ARITHMETIC in the environment chooses a slower path, for checking it:
 * `no_mulx_adx` or `gmp`. */
enum { PATH_GMP, PATH_ASSEMBLY, PATH_ASSEMBLY_MULX_ADX, PATH_ASSEMBLY_ARMV8 };
static const char *const PATH_NAMES[] = {"montgomery_squaring_on_gmp_limb_routines",
                                         "openssl_montgomery_assembly_without_mulx_adx",
                                         "openssl_montgomery_assembly_mulx_adx", "openssl_montgomery_assembly_armv8"};
static int PATH = -1;
static int HAS_MULX_AND_ADX = -1, HAS_AVX512_IFMA = -1;        /* -1: not a question for this processor */

#if defined(COREMINE_MONTGOMERY_ASSEMBLY)
/* rp = ap * bp / 2^(64 num) modulo np, below np for ap and bp below np; rp may be ap or bp. *n0 is -1 / np modulo
 * 2^64. Returns 0 only for a num it does not serve. */
int bn_mul_mont(mp_limb_t *rp, const mp_limb_t *ap, const mp_limb_t *bp, const mp_limb_t *np, const mp_limb_t *n0,
                int num);
#if defined(__x86_64__)
unsigned int OPENSSL_ia32cap_P[10];     /* the assembly reads word 2: leaf 7 of CPUID, register EBX */
#else
unsigned int OPENSSL_armv8_rsa_neonized = 0;    /* read by the assembly only above 32 limbs */
#endif
#endif

static void refuse(const char *code, const char *field, const char *detail);

static void choose_arithmetic(void) {
    const char *asked = getenv("PERP_MINER_ARITHMETIC");
    if (PATH >= 0) return;
#if defined(__x86_64__)
    unsigned int a = 0, b = 0, c = 0, d = 0;
    __get_cpuid_count(7, 0, &a, &b, &c, &d);
    HAS_MULX_AND_ADX = (b >> 8 & 1) && (b >> 19 & 1);
    HAS_AVX512_IFMA = b >> 21 & 1;
#endif
    PATH = PATH_GMP;
#if defined(COREMINE_MONTGOMERY_ASSEMBLY)
#if defined(__x86_64__)
    PATH = HAS_MULX_AND_ADX && !(asked && !strcmp(asked, "no_mulx_adx")) ? PATH_ASSEMBLY_MULX_ADX : PATH_ASSEMBLY;
    OPENSSL_ia32cap_P[2] = PATH == PATH_ASSEMBLY_MULX_ADX ? b : 0;
    if (asked && !strcmp(asked, "no_mulx_adx")) asked = NULL;
#else
    PATH = PATH_ASSEMBLY_ARMV8;
#endif
#endif
    if (asked && !strcmp(asked, "gmp")) PATH = PATH_GMP;
    else if (asked && *asked)
        refuse("invalid_field", "PERP_MINER_ARITHMETIC", "a slower path this build has: gmp, or no_mulx_adx");
}

/* The modulus in the forms the arithmetic uses. N is odd: check_statement() refuses any other. */
static void set_modulus(const mpz_t modulus) {
    mpz_t radix;
    choose_arithmetic();
    value_from_mpz(MODULUS, modulus);
    mp_limb_t inverse = MODULUS[0];                 /* correct to three bits; each step doubles them */
    for (int i = 0; i < 5; i++) inverse *= 2 - MODULUS[0] * inverse;
    MINUS_INVERSE = -inverse;
    mpz_init_set_ui(radix, 1);
    mpz_mul_2exp(radix, radix, 2 * 8 * VALUE_BYTES);
    mpz_mod(radix, radix, modulus);
    value_from_mpz(RADIX_SQUARED, radix);
    mpz_clear(radix);
}

/* One squaring by GMP's general multiplication and division: the proof and its small powers use it. */
static void square(Value x) {
    mp_limb_t wide[2 * NL], quotient[NL + 1];
    mpn_sqr(wide, x, NL);
    mpn_tdiv_qr(quotient, x, 0, wide, 2 * NL, MODULUS, NL);
}

/* out = wide / 2^2048 modulo N, for wide below N * 2^2048 (Montgomery's reduction, one limb at a time). Each step
 * adds the multiple of N that clears the lowest limb left; the limb that step carries out is kept in the place
 * it cleared and all of them are added at the end. The sum is below 2 N, so one subtraction leaves it below N. */
static void reduce(Value out, mp_limb_t wide[2 * NL]) {
    for (int i = 0; i < NL; i++) wide[i] = mpn_addmul_1(wide + i, MODULUS, NL, wide[i] * MINUS_INVERSE);
    if (mpn_add_n(out, wide + NL, wide, NL) || mpn_cmp(out, MODULUS, NL) >= 0) mpn_sub_n(out, out, MODULUS, NL);
}

/* x squared `count` times: the path of the delay computation. x goes into Montgomery form (x * 2^2048 modulo N),
 * where a squaring is one product and one reduction with no division, and comes back out at the end, so what is
 * saved and compared is the same number as before. */
static void square_many(Value x, uint64_t count) {
    mp_limb_t wide[2 * NL];
    if (count == 0) return;
#if defined(COREMINE_MONTGOMERY_ASSEMBLY)
    if (PATH != PATH_GMP) {
        static const Value one = {1};
        int served = bn_mul_mont(x, x, RADIX_SQUARED, MODULUS, &MINUS_INVERSE, NL);
        while (count-- > 0) served &= bn_mul_mont(x, x, x, MODULUS, &MINUS_INVERSE, NL);
        served &= bn_mul_mont(x, x, one, MODULUS, &MINUS_INVERSE, NL);
        if (!served) fail("multiply with the assembly this build was linked with");
        return;
    }
#endif
    mpn_mul_n(wide, x, RADIX_SQUARED, NL);
    reduce(x, wide);
    while (count-- > 0) {
        mpn_sqr(wide, x, NL);
        reduce(x, wide);
    }
    memcpy(wide, x, sizeof(Value));
    memset(wide + NL, 0, sizeof(Value));
    reduce(x, wide);
}

static void value_from_mpz(Value out, const mpz_t number) {
    size_t used = 0;
    memset(out, 0, sizeof(Value));
    mpz_export(out, &used, -1, sizeof(mp_limb_t), 0, 0, number);
}

static void value_to_mpz(mpz_t number, const Value in) {
    mpz_import(number, NL, -1, sizeof(mp_limb_t), 0, 0, in);
}

/* A saved value on disk is its 256 bytes, most significant byte first. */
static void value_to_bytes(const Value in, uint8_t out[VALUE_BYTES]) {
    for (int limb = 0; limb < NL; limb++)
        for (int b = 0; b < 8; b++) out[VALUE_BYTES - 1 - 8 * limb - b] = (uint8_t)(in[limb] >> (8 * b));
}

static void value_from_bytes(Value out, const uint8_t in[VALUE_BYTES]) {
    for (int limb = 0; limb < NL; limb++) {
        out[limb] = 0;
        for (int b = 7; b >= 0; b--) out[limb] = out[limb] << 8 | in[VALUE_BYTES - 1 - 8 * limb - b];
    }
}

/* ------------------------------------------------------------------ saved values
 *
 * One file per statement and spacing, named after h (which covers the chain, the mine, the modulus, the epoch, the
 * seed, T and the recipient). Saved value k is g squared k * spacing times, so value 0 is g itself. */

typedef struct {
    char path[4096];
    FILE *file;
    uint64_t count;                     /* saved values in the file */
} Store;

static int above_one(const Value x) {
    for (int limb = 1; limb < NL; limb++) if (x[limb]) return 1;
    return x[0] > 1;
}

static void store_read(int descriptor, uint64_t index, Value out) {
    uint8_t bytes[VALUE_BYTES];
    if (pread(descriptor, bytes, VALUE_BYTES, (off_t)(index * VALUE_BYTES)) != VALUE_BYTES)
        fail("read a saved value");
    value_from_bytes(out, bytes);
}

/* Makes the directory if it is not there, for its owner alone whatever the file-creation mask of the caller. A
 * directory that was there already is the caller's and keeps the mode it has. */
static void make_directory(const char *path) {
    if (mkdir(path, 0700) == 0) {
        if (chmod(path, 0700) != 0) fail("set the mode of the directory of saved values");
    } else if (errno != EEXIST) fail("create the directory of saved values");
}

/* Opens the file of saved values, creating it if there is none, and leaves in x the value to go on from and in
 * *done the squarings it stands for. A last value is trusted only if squaring the one before it `spacing` times
 * gives it again, and the first only if it is g: a value that was never fully written is discarded, and the count
 * of those is returned. */
static uint64_t store_open(Store *store, const Statement *st, const uint8_t h[32], const Value g, Value x,
                           uint64_t *done) {
    char name[2 + 64 + 1];
    struct stat status;
    uint64_t discarded = 0, most = st->squarings / st->spacing + 1;
    Value last;
    hex(h, 32, name);
    make_directory(st->directory);
    snprintf(store->path, sizeof store->path, "%s/%s-spacing-%" PRIu64 ".values", st->directory, name + 2,
             st->spacing);
    /* For its owner alone, whatever the file-creation mask, and never through a symbolic link: a link in the
     * file's place would have this program write, trim or disclose a file somebody else chose. */
    int descriptor = open(store->path, O_RDWR | O_CREAT | O_NOFOLLOW, 0600);
    if (descriptor < 0 && errno == ELOOP) {
        emit("{\"step\":\"failed\",\"what\":\"open the file of saved values\""
             ",\"detail\":\"a symbolic link is in its place, and the program does not write through one\"}");
        exit(1);
    }
    if (descriptor < 0 || fchmod(descriptor, 0600) != 0 || fstat(descriptor, &status) != 0)
        fail("open the file of saved values");
    store->count = (uint64_t)status.st_size / VALUE_BYTES;
    if (store->count > most) store->count = most;
    for (; store->count >= 2; store->count--, discarded++) {
        store_read(descriptor, store->count - 2, x);
        store_read(descriptor, store->count - 1, last);
        square_many(x, st->spacing);
        /* Zero and one square to themselves, so a pair of them agrees and proves nothing. */
        if (memcmp(x, last, sizeof(Value)) == 0 && above_one(x)) break;
    }
    if (store->count >= 1) {
        store_read(descriptor, 0, x);
        if (memcmp(x, g, sizeof(Value)) != 0) {
            discarded += store->count;
            store->count = 0;
        }
    }
    memcpy(x, g, sizeof(Value));
    if (store->count >= 1) store_read(descriptor, store->count - 1, x);
    *done = store->count >= 1 ? (store->count - 1) * st->spacing : 0;
    if (ftruncate(descriptor, (off_t)(store->count * VALUE_BYTES)) != 0) fail("trim the file of saved values");
    store->file = fdopen(descriptor, "r+b");
    if (!store->file || fseeko(store->file, 0, SEEK_END) != 0) fail("open the file of saved values");
    return discarded;
}

static void store_append(Store *store, const Value x) {
    uint8_t bytes[VALUE_BYTES];
    value_to_bytes(x, bytes);
    if (fwrite(bytes, 1, VALUE_BYTES, store->file) != VALUE_BYTES) fail("write a saved value");
    store->count++;
}

/* After this returns, every value appended so far has been handed to the disk. */
static void store_sync(Store *store) {
    if (fflush(store->file) != 0 || fsync(fileno(store->file)) != 0) fail("write saved values to disk");
}

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + 1e-9 * (double)t.tv_nsec;
}

/* The delay computation: x squared until `done` reaches T, saving a value at every multiple of the spacing. */
static void compute(const Statement *st, Store *store, Value x, uint64_t done) {
    uint64_t report = (st->report_every + st->spacing - 1) / st->spacing * st->spacing;
    if (store->count == 0) store_append(store, x);
    while (done < st->squarings) {
        uint64_t next = (done / st->spacing + 1) * st->spacing;       /* the next saved value, or the end */
        if (next > st->squarings) next = st->squarings;
        square_many(x, next - done);
        done = next;
        if (done % st->spacing == 0) {
            store_append(store, x);
            if (done % report == 0 && done < st->squarings) {
                store_sync(store);
                emit("{\"step\":\"saved\",\"saved_values\":%" PRIu64 ",\"squarings_done\":%" PRIu64 "}",
                     store->count, done);
            }
        }
    }
    store_sync(store);
}

/* ------------------------------------------------------------------ the prime */

/* l = hash("PERP-prime" | chain | mine | modulus identifier | n | seed | T | r | g | y | j) with its top bit and
 * its two lowest bits set. */
static void candidate_prime(const Statement *st, const mpz_t g, const mpz_t y, uint64_t hint, mpz_t ell) {
    Buffer input = {.length = 0};
    uint8_t bytes[VALUE_BYTES], digest[32], j[2] = {(uint8_t)(hint >> 8), (uint8_t)hint};
    put_tag(&input, st, "PERP-prime");
    put(&input, st->modulus_id, 32);
    put_word(&input, st->epoch);
    put(&input, st->seed, 32);
    put_word(&input, st->squarings);
    put(&input, st->recipient, st->native_solana ? 32 : 20);
    mpz_to_bytes(g, bytes, VALUE_BYTES);
    put(&input, bytes, VALUE_BYTES);
    mpz_to_bytes(y, bytes, VALUE_BYTES);
    put(&input, bytes, VALUE_BYTES);
    put(&input, j, 2);
    keccak(input.bytes, input.length, digest);
    digest[0] |= 0x80;
    digest[31] |= 0x03;
    mpz_from_bytes(ell, digest, 32);
}

/* R rounds. Round i passes when its test value, 2 + (U mod (l - 3)) with U the 512 bits of
 * hash("PERP-mr" | l | i | 0x00) | hash("PERP-mr" | l | i | 0x01), raised to (l - 1) / 2 modulo l is 1 or l - 1. */
static int passes_primality(const mpz_t ell, uint64_t rounds) {
    mpz_t d, modulus, test, last;
    uint8_t wide[64];
    int passed = 1;
    mpz_inits(d, modulus, test, last, NULL);
    mpz_fdiv_q_2exp(d, ell, 1);
    mpz_sub_ui(modulus, ell, 3);
    mpz_sub_ui(last, ell, 1);
    for (uint64_t i = 0; i < rounds && passed; i++) {
        Buffer input = {.length = 0};
        uint8_t prime[32];
        put(&input, "PERP-mr", 7);
        mpz_to_bytes(ell, prime, 32);
        put(&input, prime, 32);
        put_word(&input, i);
        input.bytes[input.length] = 0x00;
        keccak(input.bytes, input.length + 1, wide);
        input.bytes[input.length] = 0x01;
        keccak(input.bytes, input.length + 1, wide + 32);
        mpz_from_bytes(test, wide, 64);
        mpz_mod(test, test, modulus);
        mpz_add_ui(test, test, 2);
        mpz_powm(test, test, d, ell);
        passed = mpz_cmp_ui(test, 1) == 0 || mpz_cmp(test, last) == 0;
    }
    mpz_clears(d, modulus, test, last, NULL);
    return passed;
}

/* The first hint at or after --hint-from whose candidate passes. Any passing hint is as good as another. */
static uint64_t find_hint(const Statement *st, const mpz_t g, const mpz_t y, mpz_t ell) {
    for (uint64_t hint = st->hint_from; hint <= MAX_HINT; hint++) {
        candidate_prime(st, g, y, hint, ell);
        if (passes_primality(ell, st->rounds)) return hint;
    }
    refuse("no_hint_passes", "hint-from", "no hint from here to 65535 gives a candidate that passes");
    return 0;
}

/* ------------------------------------------------------------------ the proof from the saved values
 *
 * The proof value is g^Q with Q = floor(2^T / l). Write T = k*m + p with k the digit width and p < k, and
 * Q = Qh * 2^p + low, where Qh = floor(2^(k*m) / l) has the m digits d_0 ... d_(m-1) in base 2^k, least
 * significant first, produced by long division: d_(m-1-i) = floor(2^k * r_i / l) with r_i = 2^(k*i) mod l.
 *
 * With the spacing S = k * w, digit j = w*a + c multiplies g^(2^(k*j)) = (saved value a)^(2^(k*c)). So
 *
 *     g^Qh = product over c of ( product over a of (saved value a)^(d_(w*a+c)) )^(2^(k*c)).
 *
 * For each c the inner product costs one multiplication per saved value (into one bucket per digit value) and at
 * most 2 * 2^k more to combine the buckets; the outer product is Horner's rule, k squarings per c. In all about
 * T / k multiplications whatever the spacing, plus w * 2^(k+1) at most. The last p squarings and g^low finish. */

/* Multiplications and squarings of a proof's bucket method, counted for the benchmark: it scales the time of a
 * short proof to the full length by them. */
static uint64_t MULTIPLICATIONS;

static void multiply(Value out, const Value a, const Value b) {
    mp_limb_t wide[2 * NL], quotient[NL + 1];
    MULTIPLICATIONS++;
    mpn_mul_n(wide, a, b, NL);
    mpn_tdiv_qr(quotient, out, 0, wide, 2 * NL, MODULUS, NL);
}

/* out = out * in, where `one` says that out still stands for the number one. */
static void accumulate(Value out, int *one, const Value in) {
    if (*one) memcpy(out, in, sizeof(Value));
    else multiply(out, out, in);
    *one = 0;
}

/* out = in^exponent for a small positive exponent. */
static void raise(Value out, const Value in, size_t exponent) {
    int bit = 0;
    while (exponent >> (bit + 1)) bit++;
    memcpy(out, in, sizeof(Value));
    while (bit-- > 0) {
        square(out);
        MULTIPLICATIONS++;
        if (exponent >> bit & 1) multiply(out, out, in);
    }
}

static void build_proof(const Statement *st, const uint8_t *saved, uint64_t count, const mpz_t g, const mpz_t ell,
                        mpz_t proof) {
    uint64_t k = st->digit_bits, width = st->spacing / k, digits = st->squarings / k, rest = st->squarings % k;
    uint64_t passes = digits < width ? digits : width;
    size_t values = (size_t)1 << k;
    Value *bucket = malloc(values * sizeof(Value));
    uint8_t *used = malloc(values);
    Value power, running, total, value;
    int power_is_one = 1;
    mpz_t two, step, remainder, shifted, digit, low;
    if (!bucket || !used) fail("allocate the buckets of the proof");
    mpz_inits(step, remainder, shifted, digit, low, NULL);
    mpz_init_set_ui(two, 2);
    mpz_powm_ui(step, two, st->spacing, ell);

    for (uint64_t c = passes; c-- > 0;) {
        if (!power_is_one) for (uint64_t i = 0; i < k; i++) square(power);
        uint64_t a = (digits - 1 - c) / width;
        mpz_powm_ui(remainder, two, k * (digits - 1 - (width * a + c)), ell);
        memset(used, 0, values);
        for (;; a--) {
            mpz_mul_2exp(shifted, remainder, k);
            mpz_fdiv_q(digit, shifted, ell);
            unsigned long d = mpz_get_ui(digit);
            if (d) {
                if (a >= count) { errno = EIO; fail("read a saved value the proof needs"); }
                value_from_bytes(value, saved + a * VALUE_BYTES);
                int empty = !used[d];
                accumulate(bucket[d], &empty, value);
                used[d] = 1;
            }
            if (a == 0) break;
            mpz_mul(remainder, remainder, step);
            mpz_mod(remainder, remainder, ell);
        }
        /* Product over d of bucket[d]^d. Going down through the digit values in use, `running` is the product of
         * the buckets at or above d, and total gains running^(d - next digit value in use below, or 0). */
        int running_is_one = 1, total_is_one = 1;
        size_t d = values - 1;
        while (d >= 1 && !used[d]) d--;
        while (d >= 1) {
            size_t next = d - 1;
            while (next >= 1 && !used[next]) next--;
            accumulate(running, &running_is_one, bucket[d]);
            raise(value, running, d - next);
            accumulate(total, &total_is_one, value);
            d = next;
        }
        if (!total_is_one) accumulate(power, &power_is_one, total);
    }

    if (power_is_one) mpz_set_ui(proof, 1);
    else value_to_mpz(proof, power);
    for (uint64_t i = 0; i < rest; i++) {
        mpz_mul(proof, proof, proof);
        mpz_mod(proof, proof, st->modulus);
    }
    mpz_powm_ui(remainder, two, k * digits, ell);
    mpz_mul_2exp(shifted, remainder, rest);
    mpz_fdiv_q(low, shifted, ell);
    mpz_powm(low, g, low, st->modulus);
    mpz_mul(proof, proof, low);
    mpz_mod(proof, proof, st->modulus);

    mpz_clears(two, step, remainder, shifted, digit, low, NULL);
    free(bucket);
    free(used);
}

/* The verifier's equation: proof^l * g^(2^T mod l) is y or N - y. */
static int proof_holds(const Statement *st, const mpz_t g, const mpz_t y, const mpz_t ell, const mpz_t proof) {
    mpz_t q, a, b;
    mpz_inits(q, a, b, NULL);
    mpz_set_ui(q, 2);
    mpz_powm_ui(q, q, st->squarings, ell);
    mpz_powm(a, proof, ell, st->modulus);
    mpz_powm(b, g, q, st->modulus);
    mpz_mul(a, a, b);
    canonical(a, st);
    int holds = mpz_cmp(a, y) == 0;
    mpz_clears(q, a, b, NULL);
    return holds;
}

/* ------------------------------------------------------------------ arguments */

static void parse_hex(const char *name, const char *text, uint8_t *out, size_t width) {
    int well_formed = text[0] == '0' && text[1] == 'x' && strlen(text) == 2 + 2 * width;
    for (size_t i = 0; well_formed && i < 2 * width; i++) {
        char c = text[2 + i];
        int digit = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10
                  : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
        if (digit < 0) well_formed = 0;
        else out[i / 2] = (uint8_t)(i % 2 ? out[i / 2] | digit : digit << 4);
    }
    if (!well_formed) refuse("invalid_field", name, "0x and two hex digits for each byte of the field");
}

static uint64_t parse_number(const char *name, const char *text) {
    char *end;
    errno = 0;
    unsigned long long number = strtoull(text, &end, 10);
    if (errno || *end || !*text || *text == '-' || number > INT64_MAX)
        refuse("invalid_field", name, "a whole number below 2^63 in decimal");
    return number;
}

/* An amount of token base units: a whole number below 2^256 in decimal. */
static void parse_amount(const char *name, const char *text, mpz_t out) {
    size_t length = strlen(text);
    int well_formed = length >= 1 && length <= 78;
    for (size_t i = 0; well_formed && i < length; i++) well_formed = text[i] >= '0' && text[i] <= '9';
    if (well_formed) well_formed = mpz_set_str(out, text, 10) == 0 && mpz_sizeinbase(out, 2) <= 256;
    if (!well_formed) refuse("invalid_field", name, "a whole number of base units below 2^256 in decimal");
}

static int parse_yes_no(const char *name, const char *text) {
    if (!strcmp(text, "yes")) return 1;
    if (strcmp(text, "no")) refuse("invalid_field", name, "yes or no");
    return 0;
}

/* One endpoint's report: <block number>:<0x block hash>:<block timestamp>:<number of its latest block>. */
static void parse_report(const char *name, const char *text, ChainWord *chain, int tagged) {
    static const char *shape = "number:0xhash:timestamp:latest, one for each endpoint, at most 16";
    char copy[160], *part[4];
    if (chain->count == MAX_ENDPOINTS || strlen(text) >= sizeof copy) refuse("invalid_field", name, shape);
    strcpy(copy, text);
    part[0] = copy;
    for (int i = 1; i < 4; i++) {
        part[i] = strchr(part[i - 1], ':');
        if (!part[i]) refuse("invalid_field", name, shape);
        *part[i]++ = 0;
    }
    BlockReport *report = &chain->reports[chain->count++];
    report->number = parse_number(name, part[0]);
    parse_hex(name, part[1], report->hash, 32);
    report->timestamp = parse_number(name, part[2]);
    report->latest = parse_number(name, part[3]);
    report->tagged = tagged;
}

/* The arguments about the chain, which only a request to release takes. Returns 0 for a name it does not know. */
static int parse_chain_word(const char *name, const char *text, ChainWord *chain) {
    if (!strcmp(name, "commit-deadline")) {
        chain->deadline = parse_number(name, text);
        chain->has_deadline = 1;
    } else if (!strcmp(name, "settled-blocks")) {
        chain->settled_blocks = parse_number(name, text);
        chain->has_settled_blocks = 1;
        if (chain->settled_blocks == 0) refuse("invalid_field", name, "at least 1: the block itself");
    } else if (!strcmp(name, "settled-tag")) {
        if (strcmp(text, "safe") && strcmp(text, "finalized"))
            refuse("invalid_field", name, "safe or finalized");
        chain->settled_tag = text;
    } else if (!strcmp(name, "trusted-endpoint")) chain->trusted = parse_yes_no(name, text);
    else if (!strcmp(name, "boundary-report")) parse_report(name, text, chain, 0);
    else if (!strcmp(name, "tag-boundary-report")) parse_report(name, text, chain, 1);
    else return 0;
    return 1;
}

static void require_chain_word(const ChainWord *chain) {
    if (!chain->has_deadline) refuse("invalid_field", "commit-deadline", "required");
    if (chain->has_settled_blocks && chain->settled_tag)
        refuse("invalid_field", "settled-tag", "cannot be combined with settled-blocks");
    if (!chain->has_settled_blocks && !chain->settled_tag)
        refuse("invalid_field", "settled-blocks", "required unless settled-tag is given");
    for (size_t i = 0; i < chain->count; i++)
        if (chain->reports[i].tagged != (chain->settled_tag != NULL))
            refuse("invalid_field", "boundary-report", "report type must match the settlement rule");
}

/* The checks every statement passes, and the modulus in the forms the program uses. */
static void check_statement(Statement *st, const uint8_t modulus[VALUE_BYTES]) {
    if (!(modulus[0] & 0x80) || !(modulus[VALUE_BYTES - 1] & 1))
        refuse("invalid_field", "modulus", "an odd 2,048-bit number");
    if (st->squarings == 0) refuse("invalid_field", "squarings", "T is positive");
    if (st->rounds == 0) refuse("invalid_field", "rounds", "R is positive");
    if (st->digit_bits < 1 || st->digit_bits > 16) refuse("invalid_field", "digit-bits", "from 1 to 16");
    if (st->spacing == 0 || st->spacing % st->digit_bits)
        refuse("invalid_field", "spacing", "a positive multiple of digit-bits");
    if (st->report_every == 0) refuse("invalid_field", "report-every", "positive");
    if (st->hint_from > MAX_HINT) refuse("invalid_field", "hint-from", "at most 65535");
    mpz_inits(st->modulus, st->half, NULL);
    mpz_from_bytes(st->modulus, modulus, VALUE_BYTES);
    mpz_fdiv_q_2exp(st->half, st->modulus, 1);
    keccak(modulus, VALUE_BYTES, st->modulus_id);
}

/* The statement of one computation, and for `prove` (chain not NULL) what the caller read from the chain. */
static void parse(int argc, char **argv, Statement *st, ChainWord *chain) {
    const char *evm_names[] = {"chain-id", "mine", "modulus", "squarings", "rounds", "epoch", "seed", "recipient", "dir"};
    const char *native_names[] = {"genesis", "program", "currency", "modulus", "squarings", "rounds", "epoch", "seed", "recipient", "dir"};
    const char **names = st->native_solana ? native_names : evm_names;
    int name_count = st->native_solana ? 10 : 9;
    int seen[10] = {0};
    uint8_t modulus[VALUE_BYTES];
    st->spacing = DEFAULT_SPACING;
    st->digit_bits = DEFAULT_DIGIT_BITS;
    st->report_every = DEFAULT_REPORT_EVERY;
    st->hint_from = 0;
    mpz_inits(st->tip, st->budget, NULL);          /* no tip and the zero address unless told otherwise */
    for (int i = 0; i < argc; i += 2) {
        const char *name = argv[i], *text = i + 1 < argc ? argv[i + 1] : NULL;
        if (strncmp(name, "--", 2) || !text) refuse("invalid_field", name, "arguments are pairs: --name value");
        name += 2;
        for (int k = 0; k < name_count; k++) if (!strcmp(name, names[k])) seen[k] = 1;
        if (st->native_solana && !strcmp(name, "genesis")) parse_hex(name, text, st->genesis, 32);
        else if (st->native_solana && !strcmp(name, "program")) parse_hex(name, text, st->program, 32);
        else if (st->native_solana && !strcmp(name, "currency")) parse_hex(name, text, st->currency, 32);
        else if (!st->native_solana && !strcmp(name, "chain-id")) st->chain_id = parse_number(name, text);
        else if (!strcmp(name, "epoch")) st->epoch = parse_number(name, text);
        else if (!strcmp(name, "squarings")) st->squarings = parse_number(name, text);
        else if (!strcmp(name, "rounds")) st->rounds = parse_number(name, text);
        else if (!strcmp(name, "spacing")) st->spacing = parse_number(name, text);
        else if (!strcmp(name, "digit-bits")) st->digit_bits = parse_number(name, text);
        else if (!strcmp(name, "report-every")) st->report_every = parse_number(name, text);
        else if (!strcmp(name, "hint-from")) st->hint_from = parse_number(name, text);
        else if (!strcmp(name, "dir")) st->directory = text;
        else if (!st->native_solana && !strcmp(name, "mine")) parse_hex(name, text, st->mine, 20);
        else if (!strcmp(name, "recipient")) parse_hex(name, text, st->recipient, st->native_solana ? 32 : 20);
        else if (!strcmp(name, "seed")) parse_hex(name, text, st->seed, 32);
        else if (!strcmp(name, "modulus")) parse_hex(name, text, modulus, VALUE_BYTES);
        else if (!strcmp(name, "tip")) parse_amount(name, text, st->tip);
        else if (!strcmp(name, "payee")) parse_hex(name, text, st->payee, 20);
        else if (st->native_solana && !strcmp(name, "native-payee")) {
            parse_hex(name, text, st->native_payee, 32);
            st->native_payee_present = 1;
        }
        else if (!strcmp(name, "budget")) {
            parse_amount(name, text, st->budget);
            st->has_budget = 1;
        } else if (!chain || !parse_chain_word(name, text, chain)) refuse("invalid_field", name, "unknown argument");
    }
    for (int k = 0; k < name_count; k++) if (!seen[k]) refuse("invalid_field", names[k], "required");
    if (chain) require_chain_word(chain);
    if (st->native_solana) {
        if (st->rounds != 64) refuse("invalid_field", "rounds", "native mining requires all 64 rounds");
        if (st->epoch == 0) refuse("invalid_field", "epoch", "native mining epoch is positive");
        int nonzero_payee = 0;
        for (size_t i = 0; i < sizeof st->payee; i++) nonzero_payee |= st->payee[i];
        if (nonzero_payee)
            refuse("invalid_field", "payee", "native explicit routes use native-payee with exactly 32 bytes");
        if (mpz_sizeinbase(st->tip, 2) > 64 || (st->has_budget && mpz_sizeinbase(st->budget, 2) > 64))
            refuse("invalid_field", "tip", "native amounts must fit u64 deployment units");
        if (mpz_sgn(st->tip) > 0 && (!st->has_budget || mpz_cmp(st->tip, st->budget) > 0))
            refuse("invalid_field", "tip", "native positive tips require an explicit budget not smaller than the tip");
        if (!mpz_sgn(st->tip) && st->native_payee_present)
            refuse("invalid_field", "native-payee", "zero-tip native commitments retain the legacy absent route");
    }
    check_statement(st, modulus);
}

/* ------------------------------------------------------------------ printing amounts and answers */

/* An amount in base units as a JSON string in decimal: it does not fit a JSON number. */
static void print_amount(const mpz_t amount) {
    char digits[80];
    printf("\"%s\"", mpz_get_str(digits, 10, amount));
}

static void print_break_even(const mpz_t budget, const mpz_t tip) {
    mpz_t count;
    mpz_init(count);
    if (break_even_count(count, budget, tip)) print_amount(count);
    else printf("null");
    mpz_clear(count);
}

/* The fields that say why nothing is released and when to ask again, without braces. */
static void print_withheld(const Withheld *held, uint64_t deadline) {
    printf("\"code\":\"%s\",\"field\":\"%s\",\"detail\":\"%s\",\"try_again\":\"%s\",\"try_again_at\":",
           held->code, held->field, held->detail, held->try_again);
    if (held == &CLOCK_BEHIND) printf("%" PRIu64, deadline);
    else printf("null");
}

/* ------------------------------------------------------------------ the run
 *
 * `run` computes and commits. `prove` does the same and then asks for the result and the proof, which it gets only
 * if the release rule allows it; the clock it gives the rule is this machine's own and cannot be passed in. */

static int run(int argc, char **argv, int prove, int native_solana) {
    Statement st = {.native_solana = native_solana};
    ChainWord chain = {0};
    char text[2 + 2 * VALUE_BYTES + 1], text2[2 + 2 * VALUE_BYTES + 1], text3[2 + 64 + 1], text4[2 + 64 + 1];
    uint8_t h[32], w[32], c[32], bytes[VALUE_BYTES];
    Store store;
    Value base, x;
    uint64_t done;
    mpz_t g, y, ell, proof;
    parse(argc, argv, &st, prove ? &chain : NULL);
    mpz_inits(g, y, ell, proof, NULL);
    set_modulus(st.modulus);
    if (st.native_solana) {
        emit("{\"step\":\"start\",\"program\":\"perp-miner\",\"version\":\"%s\",\"domain\":\"coremine-solana-v1\""
             ",\"genesis\":\"%s\",\"program_address\":\"%s\",\"currency\":\"%s\",\"recipient\":\"%s\""
             ",\"epoch\":%" PRIu64 ",\"squarings\":%" PRIu64 ",\"rounds\":%" PRIu64 ",\"spacing\":%" PRIu64 "}",
             VERSION, hex(st.genesis,32,text),hex(st.program,32,text2),hex(st.currency,32,text3),
             hex(st.recipient,32,text4),st.epoch,st.squarings,st.rounds,st.spacing);
    } else
    emit("{\"step\":\"start\",\"program\":\"perp-miner\",\"version\":\"%s\",\"chain_id\":%" PRIu64
         ",\"mine\":\"%s\",\"modulus_identifier\":\"%s\",\"epoch\":%" PRIu64 ",\"seed\":\"%s\",\"recipient\":\"%s\""
         ",\"squarings\":%" PRIu64 ",\"rounds\":%" PRIu64 ",\"spacing\":%" PRIu64
         ",\"spacing_is_provisional\":true,\"digit_bits\":%" PRIu64 "}",
         VERSION, st.chain_id, hex(st.mine, 20, text), hex(st.modulus_id, 32, text2), st.epoch,
         hex(st.seed, 32, text3), hex(st.recipient, 20, text4), st.squarings, st.rounds, st.spacing, st.digit_bits);

    /* The terms of the commitment, said before any commitment exists. */
    int payee_named = 0;
    for (int i = 0; i < 20; i++) payee_named |= st.payee[i];
    printf("{\"step\":\"terms\",\"tip\":");
    print_amount(st.tip);
    if (st.native_solana && mpz_sgn(st.tip) > 0) {
        printf(",\"payee\":\"%s\",\"payee_present\":%s,\"paid_to\":\"%s\",\"budget\":",
               hex(st.native_payee,32,text),st.native_payee_present ? "true" : "false",
               st.native_payee_present ? "payee" : "whoever_submits_the_proof");
    } else {
        printf(",\"payee\":\"%s\",\"paid_to\":\"%s\",\"budget\":", hex(st.payee, 20, text),
               mpz_sgn(st.tip) == 0 ? "nobody" : payee_named ? "payee" : "whoever_submits_the_proof");
    }
    if (st.has_budget) {
        print_amount(st.budget);
        printf(",\"break_even_count\":");
        print_break_even(st.budget, st.tip);
    } else printf("null,\"break_even_count\":null");
    emit("}");

    compute_base(&st, h, g);
    mpz_to_bytes(g, bytes, VALUE_BYTES);
    emit("{\"step\":\"base\",\"h\":\"%s\",\"g\":\"%s\"}", hex(h, 32, text), hex(bytes, VALUE_BYTES, text2));

    value_from_mpz(base, g);
    uint64_t discarded = store_open(&store, &st, h, base, x, &done);
    emit("{\"step\":\"resume\",\"resumed\":%s,\"saved_value\":%" PRIu64 ",\"squarings_done\":%" PRIu64
         ",\"discarded_saved_values\":%" PRIu64 "}",
         store.count ? "true" : "false", store.count ? store.count - 1 : 0, done, discarded);

    uint64_t squarings_this_run = st.squarings - done;
    double started = now();
    compute(&st, &store, x, done);
    double compute_seconds = now() - started;
    value_to_mpz(y, x);
    canonical(y, &st);
    compute_fingerprint(&st, y, w);
    if (st.native_solana) {
        Buffer commitment = {.length = 0};
        const uint8_t zero_payee[32] = {0};
        if (mpz_sgn(st.tip) > 0) {
            const char tag[] = "Coremine-solana-tip-v1";
            uint8_t amount[32], present = (uint8_t)st.native_payee_present;
            put(&commitment, tag, sizeof tag - 1);
            put(&commitment, w, 32);
            mpz_to_bytes(st.tip, amount, sizeof amount);
            put(&commitment, amount, sizeof amount);
            put(&commitment, &present, 1);
            put(&commitment, st.native_payee, sizeof st.native_payee);
        } else {
            /* Byte-for-byte original zero-tip commitment; no tagged remapping. */
            put(&commitment,w,32); put_word(&commitment,0); put(&commitment,zero_payee,32);
        }
        keccak(commitment.bytes,commitment.length,c);
    } else compute_commitment(w, st.tip, st.payee, c);
    /* Of everything computed from the result, only the commitment is printed here. */
    printf("{\"step\":\"result\",\"commitment\":\"%s\",\"squarings_this_run\":%" PRIu64
           ",\"compute_seconds\":%.6f,\"saved_values\":%" PRIu64 ",\"disk_bytes\":%" PRIu64
           ",\"saved_values_file\":",
           hex(c, 32, text), squarings_this_run, compute_seconds, store.count, store.count * VALUE_BYTES);
    print_json_text(store.path);
    emit("}");
    if (!prove) {
        emit("{\"step\":\"done\"}");
        return 0;
    }

    uint64_t clock = (uint64_t)time(NULL);
    const Withheld *held = release_rule(chain.deadline, clock, chain.settled_blocks, chain.settled_tag,
                                        chain.trusted, chain.reports,
                                        chain.count);
    if (held) {
        printf("{\"step\":\"refused\",");
        print_withheld(held, chain.deadline);
        emit("}");
        return 2;
    }

    /* ---- Released. Nothing above this line prints y, w, the prime, the hint or the proof value. ---- */
    mpz_to_bytes(y, bytes, VALUE_BYTES);
    printf("{\"step\":\"release\",\"y\":\"%s\",\"fingerprint\":\"%s\",\"tip\":", hex(bytes, VALUE_BYTES, text),
           hex(w, 32, text2));
    print_amount(st.tip);
    printf(",\"payee\":\"%s\",\"commit_deadline\":%" PRIu64 ",\"clock\":%" PRIu64 ",\"boundary_block\":%" PRIu64
         ",\"boundary_hash\":\"%s\",\"boundary_timestamp\":%" PRIu64 ",\"endpoints\":%zu",
         hex(st.native_solana && mpz_sgn(st.tip)>0 ? st.native_payee : st.payee,
             st.native_solana && mpz_sgn(st.tip)>0 ? 32 : 20, text3), chain.deadline, clock, chain.reports[0].number,
         hex(chain.reports[0].hash, 32, text4), chain.reports[0].timestamp, chain.count);
    if (chain.settled_tag)
        printf(",\"settled_rule\":{\"rule\":\"chain_tag\",\"tag\":\"%s\"}", chain.settled_tag);
    emit("}");

    /* Building the proof starts here: the search for the hint is part of it. */
    started = now();
    uint64_t hint = find_hint(&st, g, y, ell);
    mpz_to_bytes(ell, bytes, 32);
    emit("{\"step\":\"prime\",\"hint\":%" PRIu64 ",\"prime\":\"%s\"}", hint, hex(bytes, 32, text));

    int descriptor = open(store.path, O_RDONLY);
    if (descriptor < 0) fail("open the file of saved values");
    const uint8_t *saved = mmap(NULL, store.count * VALUE_BYTES, PROT_READ, MAP_PRIVATE, descriptor, 0);
    if (saved == MAP_FAILED) fail("map the file of saved values");
    build_proof(&st, saved, store.count, g, ell, proof);
    canonical(proof, &st);
    double proof_seconds = now() - started;
    if (!proof_holds(&st, g, y, ell, proof))
        refuse("proof_invalid", "dir", "the proof built from the saved values does not satisfy the equation");
    mpz_to_bytes(proof, bytes, VALUE_BYTES);
    /* The fraction is against computing the whole length at the speed measured in this run, so a resumed run
     * reports the same quantity as an uninterrupted one. A run that squared nothing measured no speed. */
    char fraction[32] = "null";
    if (squarings_this_run > 0)
        snprintf(fraction, sizeof fraction, "%.6f",
                 proof_seconds / (compute_seconds * (double)st.squarings / (double)squarings_this_run));
    emit("{\"step\":\"proof\",\"pi\":\"%s\",\"verified\":true,\"proof_seconds\":%.6f"
         ",\"proof_fraction_of_computing\":%s}",
         hex(bytes, VALUE_BYTES, text), proof_seconds, fraction);
    emit("{\"step\":\"done\"}");
    return 0;
}

/* ------------------------------------------------------------------ the rules as commands
 *
 * Each prints one object and answers from its arguments alone. */

/* The value of --name among pairs "--name value", or NULL. Refuses a name outside `known` and an unpaired one. */
static const char *argument(int argc, char **argv, const char *const *known, const char *wanted) {
    const char *found = NULL;
    for (int i = 0; i < argc; i += 2) {
        int listed = 0;
        if (strncmp(argv[i], "--", 2) || i + 1 >= argc)
            refuse("invalid_field", argv[i], "arguments are pairs: --name value");
        for (const char *const *name = known; *name; name++) listed |= !strcmp(argv[i] + 2, *name);
        if (!listed) refuse("invalid_field", argv[i] + 2, "unknown argument");
        if (!strcmp(argv[i] + 2, wanted)) found = argv[i + 1];
    }
    return found;
}

static const char *required(int argc, char **argv, const char *const *known, const char *wanted) {
    const char *text = argument(argc, argv, known, wanted);
    if (!text) refuse("invalid_field", wanted, "required");
    return text;
}

static uint64_t number_or(int argc, char **argv, const char *const *known, const char *wanted, uint64_t otherwise) {
    const char *text = argument(argc, argv, known, wanted);
    return text ? parse_number(wanted, text) : otherwise;
}

/* tip --budget <base units> [--largest-count <m>] [--tip <base units>] */
static int tip_command(int argc, char **argv) {
    static const char *const known[] = {"budget", "largest-count", "tip", NULL};
    mpz_t budget, largest, tip;
    mpz_inits(budget, largest, tip, NULL);
    parse_amount("budget", required(argc, argv, known, "budget"), budget);
    uint64_t largest_count = number_or(argc, argv, known, "largest-count", 0);
    default_tip(largest, budget, largest_count);
    const char *offered = argument(argc, argv, known, "tip");
    if (offered) parse_amount("tip", offered, tip);
    else mpz_set(tip, largest);
    printf("{\"step\":\"tip\",\"budget\":");
    print_amount(budget);
    printf(",\"largest_count\":%" PRIu64 ",\"default_tip\":", largest_count);
    print_amount(largest);
    printf(",\"tip\":");
    print_amount(tip);
    printf(",\"tip_is_above_default\":%s,\"break_even_count\":", mpz_cmp(tip, largest) > 0 ? "true" : "false");
    print_break_even(budget, tip);
    emit("}");
    return 0;
}

/* wait-rule --recipient <address> --epoch <n> [--least <seconds>] [--most <seconds>] */
static int wait_command(int argc, char **argv) {
    static const char *const known[] = {"recipient", "epoch", "least", "most", NULL};
    uint8_t recipient[20];
    char text[2 + 40 + 1];
    parse_hex("recipient", required(argc, argv, known, "recipient"), recipient, 20);
    uint64_t epoch = parse_number("epoch", required(argc, argv, known, "epoch"));
    uint64_t least = number_or(argc, argv, known, "least", DEFAULT_LEAST_WAIT);
    uint64_t most = number_or(argc, argv, known, "most", DEFAULT_MOST_WAIT);
    if (most < least) refuse("invalid_field", "most", "at least --least");
    emit("{\"step\":\"wait_rule\",\"recipient\":\"%s\",\"epoch\":%" PRIu64 ",\"least\":%" PRIu64 ",\"most\":%" PRIu64
         ",\"wait_seconds\":%" PRIu64 "}",
         hex(recipient, 20, text), epoch, least, most, wait_seconds(recipient, epoch, least, most));
    return 0;
}

/* proof-margin-rule --now <unix seconds> --proof-deadline <unix seconds> [--margin <seconds>] */
static int margin_command(int argc, char **argv) {
    static const char *const known[] = {"now", "proof-deadline", "margin", NULL};
    uint64_t at = parse_number("now", required(argc, argv, known, "now"));
    uint64_t deadline = parse_number("proof-deadline", required(argc, argv, known, "proof-deadline"));
    uint64_t margin = number_or(argc, argv, known, "margin", DEFAULT_PROOF_MARGIN);
    int64_t left = (int64_t)deadline - (int64_t)at;         /* both are below 2^63 */
    emit("{\"step\":\"proof_margin_rule\",\"seconds_left\":%" PRId64 ",\"margin\":%" PRIu64 ",\"send_now\":%s}", left,
         margin, send_proof_now(left, margin) ? "true" : "false");
    return 0;
}

/* release-rule --commit-deadline <unix seconds> --clock <unix seconds> --settled-blocks <k>
 *              [--trusted-endpoint yes|no] [--boundary-report number:0xhash:timestamp:latest]... */
static int release_command(int argc, char **argv) {
    ChainWord chain = {0};
    uint64_t clock = 0;
    int has_clock = 0;
    for (int i = 0; i < argc; i += 2) {
        if (strncmp(argv[i], "--", 2) || i + 1 >= argc)
            refuse("invalid_field", argv[i], "arguments are pairs: --name value");
        if (!strcmp(argv[i] + 2, "clock")) {
            clock = parse_number("clock", argv[i + 1]);
            has_clock = 1;
        } else if (!parse_chain_word(argv[i] + 2, argv[i + 1], &chain))
            refuse("invalid_field", argv[i] + 2, "unknown argument");
    }
    require_chain_word(&chain);
    if (!has_clock) refuse("invalid_field", "clock", "required");
    const Withheld *held = release_rule(chain.deadline, clock, chain.settled_blocks, chain.settled_tag,
                                        chain.trusted, chain.reports,
                                        chain.count);
    printf("{\"step\":\"release_rule\",\"release\":%s,", held ? "false" : "true");
    if (held) print_withheld(held, chain.deadline);
    else printf("\"code\":null,\"field\":null,\"detail\":null,\"try_again\":null,\"try_again_at\":null");
    if (chain.settled_tag)
        printf(",\"settled_rule\":{\"rule\":\"chain_tag\",\"tag\":\"%s\"}", chain.settled_tag);
    emit("}");
    return 0;
}

/* ------------------------------------------------------------------ the benchmark
 *
 * The floor is the work window divided by the squarings of one delay computation: the most time one squaring may
 * take, proving and everything else on the core included, for one delay computation an epoch to fit the window.
 * The time a machine needs is its computing time per squaring, times one plus the proving fraction (the processor
 * time of building a proof over that of the computation it proves), divided by the share of the core the two had
 * between them. The margin is what is left of the floor, in percent of it; the reference machine, which by the
 * calibration needs 0.8 of the window, has 20. */

typedef struct {
    double floor_ns, workload_ns, margin_percent;
    int clears;
} Verdict;

static Verdict benchmark_verdict(double computing_ns, double proving_fraction, double core_share,
                                 uint64_t squarings, uint64_t window) {
    Verdict v;
    v.floor_ns = 1e9 * (double)window / (double)squarings;
    v.workload_ns = computing_ns * (1.0 + proving_fraction) / core_share;
    v.margin_percent = 100.0 * (1.0 - v.workload_ns / v.floor_ns);
    v.clears = v.workload_ns <= v.floor_ns;
    return v;
}

static const char *verdict_name(const Verdict *v) { return v->clears ? "clears_the_floor" : "below_the_floor"; }

static double parse_real(const char *name, const char *text) {
    char *end;
    errno = 0;
    double value = strtod(text, &end);
    if (errno || end == text || *end || !(value - value == 0)) refuse("invalid_field", name, "a number");
    return value;
}

/* benchmark-rule --computing-ns <t> --proving-fraction <h> --squarings <T> [--window <seconds>] [--core-share <s>] */
static int benchmark_rule_command(int argc, char **argv) {
    static const char *const known[] = {"computing-ns", "proving-fraction", "core-share", "squarings", "window", NULL};
    double computing = parse_real("computing-ns", required(argc, argv, known, "computing-ns"));
    double fraction = parse_real("proving-fraction", required(argc, argv, known, "proving-fraction"));
    const char *share_text = argument(argc, argv, known, "core-share");
    double share = share_text ? parse_real("core-share", share_text) : 1.0;
    uint64_t squarings = parse_number("squarings", required(argc, argv, known, "squarings"));
    uint64_t window = number_or(argc, argv, known, "window", DEFAULT_WINDOW);
    if (!(computing > 0)) refuse("invalid_field", "computing-ns", "positive");
    if (!(fraction >= 0)) refuse("invalid_field", "proving-fraction", "not negative");
    if (!(share > 0 && share <= 1)) refuse("invalid_field", "core-share", "above 0 and at most 1");
    if (squarings == 0) refuse("invalid_field", "squarings", "T is positive");
    if (window == 0) refuse("invalid_field", "window", "positive");
    Verdict v = benchmark_verdict(computing, fraction, share, squarings, window);
    emit("{\"step\":\"benchmark_rule\",\"computing_ns_per_squaring\":%.6f,\"proving_fraction\":%.6f"
         ",\"core_share\":%.6f,\"squarings\":%" PRIu64 ",\"window\":%" PRIu64 ",\"floor_ns_per_squaring\":%.6f"
         ",\"workload_ns_per_squaring\":%.6f,\"margin_percent\":%.6f,\"verdict\":\"%s\"}",
         computing, fraction, share, squarings, window, v.floor_ns, v.workload_ns, v.margin_percent,
         verdict_name(&v));
    return 0;
}

/* The processor time the calling thread has used. */
static double processor_seconds(void) {
    struct timespec t;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
    return (double)t.tv_sec + 1e-9 * (double)t.tv_nsec;
}

/* The proving half of the benchmark: what it is given, and what it measured of itself. */
typedef struct {
    const Statement *st;
    const Store *store;
    mpz_srcptr g;
    const mp_limb_t *result;
    double processor_seconds;
    uint64_t multiplications;
    int holds;
} ProofJob;

/* The search for the hint, the proof from the saved values and the check against the verifier's equation, as
 * `prove` does them, in a thread of its own that is kept to the same core as the computation. (A thread and not
 * a process: this program starts no other program and no copy of itself.) Only this thread multiplies while it
 * runs, so the count is its own. */
static void *benchmark_prove(void *argument) {
    ProofJob *job = argument;
    mpz_t y, ell, proof;
    double started = processor_seconds();
    mpz_inits(y, ell, proof, NULL);
    value_to_mpz(y, job->result);
    canonical(y, job->st);
    find_hint(job->st, job->g, y, ell);
    int descriptor = open(job->store->path, O_RDONLY);
    if (descriptor < 0) fail("open the file of saved values");
    const uint8_t *saved = mmap(NULL, job->store->count * VALUE_BYTES, PROT_READ, MAP_PRIVATE, descriptor, 0);
    if (saved == MAP_FAILED) fail("map the file of saved values");
    MULTIPLICATIONS = 0;
    build_proof(job->st, saved, job->store->count, job->g, ell, proof);
    canonical(proof, job->st);
    job->holds = proof_holds(job->st, job->g, y, ell, proof);
    job->multiplications = MULTIPLICATIONS;
    munmap((void *)saved, job->store->count * VALUE_BYTES);
    close(descriptor);
    mpz_clears(y, ell, proof, NULL);
    job->processor_seconds = processor_seconds() - started;
    return NULL;
}

/* benchmark --modulus 0x<256 bytes> --squarings <T> --dir <directory> [--window <seconds>] [--seconds <duration>]
 *           [--cpu <number>] [--rounds <R>] [--spacing <S>] [--digit-bits <k>]
 *
 * Without --seconds it is the full-length job: T squarings computed and saved, then T more while the first T are
 * proved beside them. With --seconds the same job is cut to a length that takes about that long, the proving
 * fraction is scaled to the full length by the count of multiplications a proof of that length makes, and the
 * verdict is provisional. --seconds 60 is the one-minute form. */
static int benchmark_command(int argc, char **argv) {
    static const char *const known[] = {"modulus", "squarings", "dir",     "window",     "seconds",
                                        "cpu",     "rounds",    "spacing", "digit-bits", NULL};
    Statement st = {0};
    uint8_t modulus[VALUE_BYTES], h[32];
    char directory[4096];
    parse_hex("modulus", required(argc, argv, known, "modulus"), modulus, VALUE_BYTES);
    uint64_t length = st.squarings = parse_number("squarings", required(argc, argv, known, "squarings"));
    const char *parent = required(argc, argv, known, "dir");
    uint64_t window = number_or(argc, argv, known, "window", DEFAULT_WINDOW);
    const char *seconds_text = argument(argc, argv, known, "seconds");
    uint64_t seconds = seconds_text ? parse_number("seconds", seconds_text) : 0;
    const char *cpu_text = argument(argc, argv, known, "cpu");
    st.rounds = number_or(argc, argv, known, "rounds", DEFAULT_ROUNDS);
    st.spacing = number_or(argc, argv, known, "spacing", DEFAULT_SPACING);
    st.digit_bits = number_or(argc, argv, known, "digit-bits", DEFAULT_DIGIT_BITS);
    st.report_every = DEFAULT_REPORT_EVERY;
    mpz_inits(st.tip, st.budget, NULL);
    check_statement(&st, modulus);
    if (window == 0) refuse("invalid_field", "window", "positive");
    if (seconds_text && seconds == 0) refuse("invalid_field", "seconds", "positive");
    set_modulus(st.modulus);

    /* One core for everything that follows, the proving thread included: it inherits the choice. */
#if defined(__linux__)
    uint64_t cpu = cpu_text ? parse_number("cpu", cpu_text) : (uint64_t)sched_getcpu();
    cpu_set_t only;
    CPU_ZERO(&only);
    if (cpu >= CPU_SETSIZE) refuse("invalid_field", "cpu", "not a processor of this machine");
    CPU_SET(cpu, &only);
    if (sched_setaffinity(0, sizeof only, &only) != 0)
        refuse("invalid_field", "cpu", "this process may not run on that processor");
    const int one_core = 1;
#else
    /* A system that cannot keep a process to one core (macOS). The two threads may run on two cores: the time per
     * squaring and the proving fraction are still each thread's own processor time, but a neighbour on the core
     * no longer shows in the core share, so the verdict is provisional at any length and the step says why. */
    uint64_t cpu = 0;
    const int one_core = 0;
    if (cpu_text) refuse("invalid_field", "cpu", "this system cannot keep a process to one processor core");
#endif

    /* The computation that is proved (epoch 0) and the one computed beside its proof (epoch 1). */
    Statement before = st, after = st;
    Value base, x, result;
    mpz_t g0, g1;
    mpz_inits(g0, g1, NULL);
    after.epoch = 1;
    compute_base(&before, h, g0);
    value_from_mpz(base, g0);

    uint64_t k = st.digit_bits, width = st.spacing / k, measured = length;
    double fixed = (double)width * 2.0 * (double)((uint64_t)1 << k);     /* multiplications whatever the length */
    if (seconds) {
        /* The job takes about 2 n squarings and n / k + fixed multiplications: choose n to fill the duration. */
        memcpy(x, base, sizeof(Value));
        double started = processor_seconds();
        square_many(x, PROBE_SQUARINGS);
        double each = (processor_seconds() - started) / PROBE_SQUARINGS;
        double fits = ((double)seconds / each - fixed) / (2.0 + 1.0 / (double)k);
        if (fits < (double)st.spacing)
            refuse("invalid_field", "seconds", "too few for one saved value and its proof at this spacing");
        if (fits < (double)length) measured = (uint64_t)(fits / (double)st.spacing) * st.spacing;
    }
    int full = measured == length;
    const char *form = full ? "full" : seconds == 60 ? "one_minute" : "shortened";
    Verdict floor = benchmark_verdict(1, 0, 1, length, window);
    printf("{\"step\":\"start\",\"program\":\"perp-miner\",\"version\":\"%s\",\"command\":\"benchmark\""
           ",\"cpu\":%" PRIu64 ",\"squarings\":%" PRIu64 ",\"window\":%" PRIu64
           ",\"floor_ns_per_squaring\":%.6f,\"seconds\":",
           VERSION, cpu, length, window, floor.floor_ns);
    if (seconds) printf("%" PRIu64, seconds);
    else printf("null");
    emit(",\"form\":\"%s\",\"measured_squarings\":%" PRIu64 ",\"rounds\":%" PRIu64 ",\"spacing\":%" PRIu64
         ",\"spacing_is_provisional\":true,\"digit_bits\":%" PRIu64 "}",
         form, measured, st.rounds, st.spacing, st.digit_bits);

    make_directory(parent);
    snprintf(directory, sizeof directory, "%s/benchmark-%ld", parent, (long)getpid());
    before.directory = after.directory = directory;
    before.squarings = after.squarings = measured;

    /* First the computation that will be proved, alone on the core. */
    Store proved, computed;
    uint64_t done;
    compute_base(&before, h, g0);
    value_from_mpz(base, g0);
    store_open(&proved, &before, h, base, x, &done);
    double wall = now(), processor = processor_seconds();
    compute(&before, &proved, x, done);
    double alone_ns = 1e9 * (processor_seconds() - processor) / (double)(measured - done);
    emit("{\"step\":\"prepared\",\"squarings\":%" PRIu64 ",\"seconds\":%.6f,\"computing_alone_ns_per_squaring\":%.6f"
         ",\"saved_values\":%" PRIu64 ",\"disk_bytes\":%" PRIu64 "}",
         measured, now() - wall, alone_ns, proved.count, proved.count * VALUE_BYTES);
    fclose(proved.file);
    memcpy(result, x, sizeof(Value));

    /* Then the complete job: the next computation, with its values saved, while the first is proved. */
    ProofJob report = {.st = &before, .store = &proved, .g = g0, .result = result};
    pthread_t prover;
    wall = now();
    processor = processor_seconds();
    if (pthread_create(&prover, NULL, benchmark_prove, &report) != 0) fail("start the proving thread");
    compute_base(&after, h, g1);
    value_from_mpz(base, g1);
    store_open(&computed, &after, h, base, x, &done);
    compute(&after, &computed, x, done);
    double computing = processor_seconds() - processor;
    fclose(computed.file);
    if (pthread_join(prover, NULL) != 0) fail("wait for the proving thread");
    double elapsed = now() - wall;
    unlink(proved.path);
    unlink(computed.path);
    rmdir(directory);
    if (!report.holds)
        refuse("proof_invalid", "dir", "the proof built from the saved values does not satisfy the equation");

    double computing_ns = 1e9 * computing / (double)measured;
    double at_this_length = report.processor_seconds / computing, fraction = at_this_length;
    if (!full && report.multiplications > 0) {
        /* A proof of the full length makes T / k + fixed multiplications; each is taken at the time measured. */
        double each = report.processor_seconds / (double)report.multiplications;
        fraction = each * ((double)length / (double)k + fixed) / (computing / (double)measured * (double)length);
    }
    double share = (computing + report.processor_seconds) / elapsed;
    if (share > 1) share = 1;
    Verdict v = benchmark_verdict(computing_ns, fraction, share, length, window);
    emit("{\"step\":\"benchmark\",\"form\":\"%s\",\"provisional\":%s,\"cpu\":%" PRIu64 ",\"squarings\":%" PRIu64
         ",\"window\":%" PRIu64 ",\"measured_squarings\":%" PRIu64 ",\"seconds\":%.6f"
         ",\"elapsed_ns_per_squaring\":%.6f,\"computing_ns_per_squaring\":%.6f"
         ",\"computing_alone_ns_per_squaring\":%.6f,\"proving_fraction\":%.6f"
         ",\"proving_fraction_at_measured_length\":%.6f,\"proof_seconds\":%.6f"
         ",\"proof_multiplications\":%" PRIu64 ",\"core_share\":%.6f,\"workload_ns_per_squaring\":%.6f"
         ",\"floor_ns_per_squaring\":%.6f,\"margin_percent\":%.6f,\"verdict\":\"%s\",\"kept_to_one_core\":%s}",
         form, full && one_core ? "false" : "true", cpu, length, window, measured, elapsed,
         1e9 * elapsed / (double)measured, computing_ns, alone_ns, fraction, at_this_length, report.processor_seconds,
         report.multiplications, share, v.workload_ns, v.floor_ns, v.margin_percent, verdict_name(&v),
         one_core ? "true" : "false");
    emit("{\"step\":\"done\"}");
    return 0;
}

/* arithmetic: the arithmetic path this run would use for the delay computation (choose_arithmetic), the paths
 * this build has, and what of this processor bears on the choice. */
static int arithmetic_command(void) {
    static const char *const answers[] = {"null", "false", "true"};
    choose_arithmetic();
    printf("{\"step\":\"arithmetic\",\"program\":\"perp-miner\",\"version\":\"%s\",\"delay_computation\":\"%s\""
           ",\"paths_in_this_build\":[",
           VERSION, PATH_NAMES[PATH]);
#if defined(COREMINE_MONTGOMERY_ASSEMBLY) && defined(__x86_64__)
    printf("\"%s\",\"%s\",", PATH_NAMES[PATH_ASSEMBLY_MULX_ADX], PATH_NAMES[PATH_ASSEMBLY]);
#elif defined(COREMINE_MONTGOMERY_ASSEMBLY)
    printf("\"%s\",", PATH_NAMES[PATH_ASSEMBLY_ARMV8]);
#endif
    printf("\"%s\"],\"proof\":\"gmp_multiplication_and_division\",\"gmp\":\"%s\",\"openssl\":", PATH_NAMES[PATH_GMP],
           gmp_version);
#if defined(COREMINE_MONTGOMERY_ASSEMBLY)
    printf("\"%s\"", COREMINE_MONTGOMERY_ASSEMBLY);
#else
    printf("null");
#endif
    emit(",\"limb_bits\":%d,\"uses_vector_instructions\":false,\"processor\":\"%s\""
         ",\"processor_has_mulx_and_adx\":%s,\"processor_has_avx512_ifma\":%s}",
         GMP_LIMB_BITS,
#if defined(__x86_64__)
         "x86_64",
#elif defined(__aarch64__)
         "aarch64",
#else
         "other",
#endif
         answers[HAS_MULX_AND_ADX + 1], answers[HAS_AVX512_IFMA + 1]);
    return 0;
}

int main(int argc, char **argv) {
    const char *command = argc >= 2 ? argv[1] : "";
    if (!strcmp(command, "run")) return run(argc - 2, argv + 2, 0, 0);
    if (!strcmp(command, "prove")) return run(argc - 2, argv + 2, 1, 0);
    if (!strcmp(command, "native-run")) return run(argc - 2, argv + 2, 0, 1);
    if (!strcmp(command, "native-prove")) return run(argc - 2, argv + 2, 1, 1);
    if (!strcmp(command, "tip")) return tip_command(argc - 2, argv + 2);
    if (!strcmp(command, "wait-rule")) return wait_command(argc - 2, argv + 2);
    if (!strcmp(command, "proof-margin-rule")) return margin_command(argc - 2, argv + 2);
    if (!strcmp(command, "release-rule")) return release_command(argc - 2, argv + 2);
    if (!strcmp(command, "benchmark")) return benchmark_command(argc - 2, argv + 2);
    if (!strcmp(command, "benchmark-rule")) return benchmark_rule_command(argc - 2, argv + 2);
    if (!strcmp(command, "arithmetic")) return arithmetic_command();
    if (!strcmp(command, "version")) {      /* what a release's compatibility manifest names this program by */
        emit("{\"step\":\"version\",\"program\":\"perp-miner\",\"version\":\"%s\"}", VERSION);
        return 0;
    }
    refuse("invalid_field", "command",
           "usage: perp-miner run|prove|native-run|native-prove|tip|wait-rule|proof-margin-rule|release-rule|benchmark|benchmark-rule"
           " --name value ... | version | arithmetic");
    return 2;
}
