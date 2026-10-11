# The reference miner built from source for the machine at hand, with its C compiler and its GMP.
# Needs a C compiler and the GMP library with its header (gmp.h). The builds for each published platform, which
# link OpenSSL's Montgomery multiplication in assembly, are made by build_artifacts.py (ticket 178).
BUILD ?= build
CC ?= cc
CFLAGS ?= -O2 -Wall -Wextra -std=c11

$(BUILD)/perp-miner: src/miner.c
	mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -pthread -o $@ src/miner.c -lgmp

clean:
	rm -rf $(BUILD)

.PHONY: clean
