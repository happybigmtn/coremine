/* The reference miner: one delay computation for one recipient on one processor core.
 *
 * Given a seed, a mining epoch number, a recipient address and the fixed values of a mine, it computes the base,
 * runs the delay computation while saving intermediate values to disk, and builds the proof from the saved values.
 * It reads no chain, loads no key and sends nothing. The constructions are those of
 * docs/specs/prrp/token-and-mining.md, sections 2 and 3.4 to 3.6, byte for byte as described in
 * docs/specs/perp-mining-vectors/README.md. It prints one JSON object per step; README.md beside the Makefile
 * lists the steps and their fields.
 *
 * Research code. It does not run in constant time, and a passing check authorizes no deployment or signing.
 */
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <fcntl.h>
#include <gmp.h>
#include <inttypes.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#if GMP_LIMB_BITS != 64 || GMP_NAIL_BITS != 0
#error "this program is written for 64-bit limbs"
#endif

#define VALUE_BYTES 256                 /* a value modulo N: 2,048 bits */
#define NL (VALUE_BYTES / 8)            /* its limbs */
#define BASE_BLOCKS 9
#define MAX_HINT 0xFFFF
#define VERSION "0.1.0"
#define DEFAULT_SPACING 2400            /* provisional, and so is the digit width: see README.md */
#define DEFAULT_DIGIT_BITS 12
#define DEFAULT_REPORT_EVERY (1 << 24)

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

typedef struct { uint8_t bytes[800]; size_t length; } Buffer;

static void put(Buffer *buffer, const void *bytes, size_t length) {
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
    uint8_t mine[20], recipient[20], seed[32], modulus_id[32];
    mpz_t modulus, half;
    uint64_t spacing, digit_bits, report_every, hint_from;
    const char *directory;
} Statement;

static void put_tag(Buffer *buffer, const Statement *st, const char *label) {
    put(buffer, label, strlen(label));
    put_word(buffer, st->chain_id);
    put(buffer, st->mine, 20);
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
    put(&input, st->recipient, 20);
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

/* c = hash("PERP-commit" | chain | mine | n | r | y), y canonical in its 256 bytes. */
static void compute_commitment(const Statement *st, const mpz_t y, uint8_t c[32]) {
    Buffer input = {.length = 0};
    uint8_t bytes[VALUE_BYTES];
    put_tag(&input, st, "PERP-commit");
    put_word(&input, st->epoch);
    put(&input, st->recipient, 20);
    mpz_to_bytes(y, bytes, VALUE_BYTES);
    put(&input, bytes, VALUE_BYTES);
    keccak(input.bytes, input.length, c);
}

/* ------------------------------------------------------------------ arithmetic modulo N on fixed-width values */

typedef mp_limb_t Value[NL];            /* least significant limb first, always below N */
static mp_limb_t MODULUS[NL];

static void square(Value x) {
    mp_limb_t wide[2 * NL], quotient[NL + 1];
    mpn_sqr(wide, x, NL);
    mpn_tdiv_qr(quotient, x, 0, wide, 2 * NL, MODULUS, NL);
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
    if (mkdir(st->directory, 0777) != 0 && errno != EEXIST) fail("create the directory of saved values");
    snprintf(store->path, sizeof store->path, "%s/%s-spacing-%" PRIu64 ".values", st->directory, name + 2,
             st->spacing);
    int descriptor = open(store->path, O_RDWR | O_CREAT, 0666);
    if (descriptor < 0 || fstat(descriptor, &status) != 0) fail("open the file of saved values");
    store->count = (uint64_t)status.st_size / VALUE_BYTES;
    if (store->count > most) store->count = most;
    for (; store->count >= 2; store->count--, discarded++) {
        store_read(descriptor, store->count - 2, x);
        store_read(descriptor, store->count - 1, last);
        for (uint64_t i = 0; i < st->spacing; i++) square(x);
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
        square(x);
        done++;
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
    put(&input, st->recipient, 20);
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

static void multiply(Value out, const Value a, const Value b) {
    mp_limb_t wide[2 * NL], quotient[NL + 1];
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

static void parse(int argc, char **argv, Statement *st) {
    const char *names[] = {"chain-id", "mine", "modulus", "squarings", "rounds", "epoch", "seed", "recipient", "dir"};
    int seen[9] = {0};
    uint8_t modulus[VALUE_BYTES];
    st->spacing = DEFAULT_SPACING;
    st->digit_bits = DEFAULT_DIGIT_BITS;
    st->report_every = DEFAULT_REPORT_EVERY;
    st->hint_from = 0;
    for (int i = 0; i < argc; i += 2) {
        const char *name = argv[i], *text = i + 1 < argc ? argv[i + 1] : NULL;
        if (strncmp(name, "--", 2) || !text) refuse("invalid_field", name, "arguments are pairs: --name value");
        name += 2;
        for (int k = 0; k < 9; k++) if (!strcmp(name, names[k])) seen[k] = 1;
        if (!strcmp(name, "chain-id")) st->chain_id = parse_number(name, text);
        else if (!strcmp(name, "epoch")) st->epoch = parse_number(name, text);
        else if (!strcmp(name, "squarings")) st->squarings = parse_number(name, text);
        else if (!strcmp(name, "rounds")) st->rounds = parse_number(name, text);
        else if (!strcmp(name, "spacing")) st->spacing = parse_number(name, text);
        else if (!strcmp(name, "digit-bits")) st->digit_bits = parse_number(name, text);
        else if (!strcmp(name, "report-every")) st->report_every = parse_number(name, text);
        else if (!strcmp(name, "hint-from")) st->hint_from = parse_number(name, text);
        else if (!strcmp(name, "dir")) st->directory = text;
        else if (!strcmp(name, "mine")) parse_hex(name, text, st->mine, 20);
        else if (!strcmp(name, "recipient")) parse_hex(name, text, st->recipient, 20);
        else if (!strcmp(name, "seed")) parse_hex(name, text, st->seed, 32);
        else if (!strcmp(name, "modulus")) parse_hex(name, text, modulus, VALUE_BYTES);
        else refuse("invalid_field", name, "unknown argument");
    }
    for (int k = 0; k < 9; k++) if (!seen[k]) refuse("invalid_field", names[k], "required");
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

/* ------------------------------------------------------------------ the run */

static int run(int argc, char **argv) {
    Statement st = {0};
    char text[2 + 2 * VALUE_BYTES + 1], text2[2 + 2 * VALUE_BYTES + 1], text3[2 + 64 + 1], text4[2 + 64 + 1];
    uint8_t h[32], c[32], bytes[VALUE_BYTES];
    Store store;
    Value base, x;
    uint64_t done;
    mpz_t g, y, ell, proof;
    parse(argc, argv, &st);
    mpz_inits(g, y, ell, proof, NULL);
    value_from_mpz(MODULUS, st.modulus);
    emit("{\"step\":\"start\",\"program\":\"perp-miner\",\"version\":\"%s\",\"chain_id\":%" PRIu64
         ",\"mine\":\"%s\",\"modulus_identifier\":\"%s\",\"epoch\":%" PRIu64 ",\"seed\":\"%s\",\"recipient\":\"%s\""
         ",\"squarings\":%" PRIu64 ",\"rounds\":%" PRIu64 ",\"spacing\":%" PRIu64
         ",\"spacing_is_provisional\":true,\"digit_bits\":%" PRIu64 "}",
         VERSION, st.chain_id, hex(st.mine, 20, text), hex(st.modulus_id, 32, text2), st.epoch,
         hex(st.seed, 32, text3), hex(st.recipient, 20, text4), st.squarings, st.rounds, st.spacing, st.digit_bits);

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
    compute_commitment(&st, y, c);
    mpz_to_bytes(y, bytes, VALUE_BYTES);
    printf("{\"step\":\"result\",\"y\":\"%s\",\"commitment\":\"%s\",\"squarings_this_run\":%" PRIu64
           ",\"compute_seconds\":%.6f,\"saved_values\":%" PRIu64 ",\"disk_bytes\":%" PRIu64
           ",\"saved_values_file\":",
           hex(bytes, VALUE_BYTES, text), hex(c, 32, text2), squarings_this_run, compute_seconds, store.count,
           store.count * VALUE_BYTES);
    print_json_text(store.path);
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

int main(int argc, char **argv) {
    if (argc >= 2 && !strcmp(argv[1], "run")) return run(argc - 2, argv + 2);
    refuse("invalid_field", "command", "usage: perp-miner run --name value ...");
    return 2;
}
