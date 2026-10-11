# The reference miner for 64-bit Intel and AMD Linux. Builds for other platforms are ticket 178.
# Needs a C compiler and the GMP library with its header (gmp.h).
BUILD ?= build
CC ?= cc
CFLAGS ?= -O2 -Wall -Wextra -std=c11

$(BUILD)/perp-miner: src/miner.c
	mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -pthread -o $@ src/miner.c -lgmp

clean:
	rm -rf $(BUILD)

.PHONY: clean
