/**
 * Program IDL in camelCase format in order to be used in JS/TS.
 *
 * Note that this is only a type helper and is not the actual IDL. The original
 * IDL can be found at `target/idl/solana.json`.
 */
export type Solana = {
  "address": "268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm",
  "metadata": {
    "name": "solana",
    "version": "0.1.0",
    "spec": "0.1.0",
    "description": "Created with Anchor"
  },
  "instructions": [
    {
      "name": "admitNativePdaRootTip",
      "discriminator": [
        51,
        69,
        90,
        134,
        51,
        180,
        191,
        3
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "verification"
        },
        {
          "name": "membership"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "tipTerms",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "consent",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  112,
                  100,
                  97,
                  45,
                  116,
                  105,
                  112,
                  45,
                  99,
                  111,
                  110,
                  115,
                  101,
                  110,
                  116,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: only the genuine runtime Instructions sysvar is accepted."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "admitNativePdaTip",
      "discriminator": [
        85,
        253,
        197,
        119,
        13,
        147,
        18,
        122
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "verification"
        },
        {
          "name": "commitment"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "tipTerms",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "consent",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  112,
                  100,
                  97,
                  45,
                  116,
                  105,
                  112,
                  45,
                  99,
                  111,
                  110,
                  115,
                  101,
                  110,
                  116,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: only the genuine runtime Instructions sysvar is accepted."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "admitNativeProof",
      "discriminator": [
        164,
        20,
        128,
        240,
        99,
        33,
        68,
        144
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "verification"
        },
        {
          "name": "commitment"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "helper",
          "docs": [
            "The recipient's authorization of this payer; required when payer != recipient."
          ],
          "optional": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "admitNativeRootProof",
      "discriminator": [
        206,
        221,
        91,
        43,
        251,
        246,
        163,
        115
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "verification"
        },
        {
          "name": "membership"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "helper",
          "docs": [
            "The recipient's authorization of this payer; required when payer != recipient."
          ],
          "optional": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "admitNativeRootTip",
      "discriminator": [
        139,
        162,
        103,
        84,
        229,
        173,
        80,
        123
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "verification"
        },
        {
          "name": "membership"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "tipTerms",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "recipientAuthority",
          "signer": true,
          "optional": true,
          "address": "verification.recipient"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "admitNativeTip",
      "discriminator": [
        27,
        71,
        116,
        254,
        137,
        179,
        249,
        122
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "verification"
        },
        {
          "name": "commitment"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "tipTerms",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "recipientAuthority",
          "signer": true,
          "optional": true,
          "address": "verification.recipient"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime sysvar authenticates the adjacent epoch prefix."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "advanceEpoch",
      "discriminator": [
        93,
        138,
        234,
        218,
        241,
        230,
        132,
        38
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "writable": true
        },
        {
          "name": "latestEpoch",
          "writable": true,
          "optional": true
        },
        {
          "name": "nextEpoch",
          "docs": [
            "CHECK: the delegated start handler validates the next epoch PDA before initialization."
          ],
          "writable": true
        },
        {
          "name": "lastSeededEpoch",
          "docs": [
            "Omit when it equals latest_epoch: its existing typed handle is reused."
          ],
          "optional": true
        },
        {
          "name": "slotHashes",
          "docs": [
            "CHECK: only the canonical retained block hashes are accepted."
          ],
          "address": "SysvarS1otHashes111111111111111111111111111"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "miningProgram"
        }
      ],
      "args": []
    },
    {
      "name": "advanceNativeProof",
      "discriminator": [
        45,
        199,
        167,
        116,
        142,
        116,
        227,
        244
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "verification",
          "writable": true
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "expectedSequence",
          "type": "u64"
        }
      ]
    },
    {
      "name": "advanceNativeProofBatch",
      "discriminator": [
        161,
        153,
        141,
        222,
        106,
        30,
        212,
        104
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "verification",
          "writable": true
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "expectedSequence",
          "type": "u64"
        },
        {
          "name": "work",
          "type": "u64"
        }
      ]
    },
    {
      "name": "authorizeNativePdaRootTip",
      "discriminator": [
        52,
        134,
        135,
        55,
        241,
        223,
        79,
        157
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "verification"
        },
        {
          "name": "membership"
        },
        {
          "name": "claim",
          "docs": [
            "CHECK: only its exact canonical future claim address is used, not its data."
          ]
        },
        {
          "name": "tipTerms",
          "docs": [
            "CHECK: only its exact canonical future terms address is used, not its data."
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "consent",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  112,
                  100,
                  97,
                  45,
                  116,
                  105,
                  112,
                  45,
                  99,
                  111,
                  110,
                  115,
                  101,
                  110,
                  116,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "recipient",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: only the genuine runtime Instructions sysvar is accepted."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "authorizeNativePdaTip",
      "discriminator": [
        255,
        170,
        194,
        226,
        56,
        31,
        143,
        207
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "verification"
        },
        {
          "name": "commitment"
        },
        {
          "name": "claim",
          "docs": [
            "CHECK: only its exact canonical future claim address is used, not its data."
          ]
        },
        {
          "name": "tipTerms",
          "docs": [
            "CHECK: only its exact canonical future terms address is used, not its data."
          ],
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "consent",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  112,
                  100,
                  97,
                  45,
                  116,
                  105,
                  112,
                  45,
                  99,
                  111,
                  110,
                  115,
                  101,
                  110,
                  116,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "recipient",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: only the genuine runtime Instructions sysvar is accepted."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "authorizeNativePdaWork",
      "discriminator": [
        224,
        68,
        147,
        17,
        155,
        225,
        245,
        34
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "recipient",
          "docs": [
            "Genuine off-curve signer authority is supplied by the runtime, not data."
          ],
          "signer": true
        },
        {
          "name": "receipt",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  112,
                  100,
                  97,
                  45,
                  119,
                  111,
                  114,
                  107,
                  45,
                  99,
                  111,
                  110,
                  115,
                  101,
                  110,
                  116,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              },
              {
                "kind": "account",
                "path": "epoch"
              },
              {
                "kind": "account",
                "path": "recipient"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime Instructions sysvar only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "beginNativeProof",
      "discriminator": [
        161,
        140,
        205,
        236,
        41,
        235,
        213,
        202
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "verification",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  112,
                  114,
                  111,
                  111,
                  102
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              },
              {
                "kind": "account",
                "path": "epoch"
              },
              {
                "kind": "account",
                "path": "payer"
              },
              {
                "kind": "arg",
                "path": "transcript"
              }
            ]
          }
        },
        {
          "name": "helper",
          "docs": [
            "The recipient's authorization of this payer; required when payer != recipient."
          ],
          "writable": true,
          "optional": true
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "transcript",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        },
        {
          "name": "recipient",
          "type": "pubkey"
        },
        {
          "name": "hint",
          "type": "u16"
        }
      ]
    },
    {
      "name": "beginNativeRootPath",
      "discriminator": [
        43,
        84,
        149,
        125,
        221,
        143,
        156,
        25
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch"
        },
        {
          "name": "root"
        },
        {
          "name": "verification"
        },
        {
          "name": "membership",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  114,
                  111,
                  111,
                  116,
                  45,
                  112,
                  97,
                  116,
                  104,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "verification"
              },
              {
                "kind": "account",
                "path": "payer"
              },
              {
                "kind": "arg",
                "path": "binding"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "binding",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        },
        {
          "name": "position",
          "type": "u64"
        },
        {
          "name": "length",
          "type": "u64"
        },
        {
          "name": "pathHash",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        },
        {
          "name": "tip",
          "type": "u64"
        },
        {
          "name": "payee",
          "type": {
            "option": "pubkey"
          }
        }
      ]
    },
    {
      "name": "checkEpochAdvance",
      "discriminator": [
        216,
        64,
        84,
        74,
        78,
        2,
        6,
        242
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "latestEpoch",
          "optional": true
        },
        {
          "name": "slotHashes",
          "docs": [
            "CHECK: only canonical retained block hashes are accepted."
          ],
          "address": "SysvarS1otHashes111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "claimNativeAirdrop",
      "discriminator": [
        48,
        217,
        220,
        20,
        24,
        34,
        253,
        4
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "supply",
          "relations": [
            "currency"
          ]
        },
        {
          "name": "airdrop",
          "writable": true
        },
        {
          "name": "claim",
          "docs": [
            "CHECK: the Gate initializes/validates the permanent recipient-bound receipt PDA."
          ],
          "writable": true
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "currency"
          ]
        },
        {
          "name": "destination",
          "docs": [
            "CHECK: the Gate validates the exact pre-existing recipient ATA; no beneficiary account slot is needed."
          ],
          "writable": true
        },
        {
          "name": "tokenGateProgram"
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "recipientAddress",
          "type": "pubkey"
        },
        {
          "name": "amount",
          "type": "u64"
        },
        {
          "name": "position",
          "type": "u64"
        },
        {
          "name": "path",
          "type": {
            "vec": {
              "array": [
                "u8",
                32
              ]
            }
          }
        }
      ]
    },
    {
      "name": "claimNativeAirdropStaged",
      "discriminator": [
        18,
        210,
        177,
        21,
        147,
        10,
        242,
        144
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "supply",
          "relations": [
            "currency"
          ]
        },
        {
          "name": "airdrop",
          "writable": true
        },
        {
          "name": "proof"
        },
        {
          "name": "claim",
          "docs": [
            "CHECK: the fixed Gate validates the permanent recipient receipt during issuance."
          ],
          "writable": true
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "currency"
          ]
        },
        {
          "name": "destination",
          "docs": [
            "CHECK: Gate validates the exact existing ATA against the buffered recipient."
          ],
          "writable": true
        },
        {
          "name": "tokenGateProgram"
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeClaim",
      "discriminator": [
        45,
        185,
        131,
        54,
        148,
        99,
        182,
        34
      ],
      "accounts": [
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: fixed original rent recipient; this account receives lamports only."
          ],
          "writable": true,
          "address": "claim.rent_recipient"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        },
        {
          "name": "currency",
          "relations": [
            "claim"
          ]
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeCommitment",
      "discriminator": [
        254,
        222,
        82,
        146,
        128,
        190,
        101,
        28
      ],
      "accounts": [
        {
          "name": "commitment",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: fixed original rent recipient; this account receives lamports only."
          ],
          "writable": true,
          "address": "commitment.rent_recipient"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        },
        {
          "name": "currency",
          "relations": [
            "commitment"
          ]
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeEpoch",
      "discriminator": [
        54,
        173,
        231,
        31,
        111,
        137,
        54,
        143
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: fixed original rent recipient; this account receives lamports only."
          ],
          "writable": true,
          "address": "epoch.rent_recipient"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "closeNativePdaWork",
      "discriminator": [
        123,
        89,
        80,
        214,
        9,
        93,
        157,
        24
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "receipt",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: immutable refund destination, never caller-selected."
          ],
          "writable": true,
          "address": "receipt.rent_recipient"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime Instructions sysvar only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeProof",
      "discriminator": [
        186,
        228,
        221,
        240,
        99,
        18,
        181,
        65
      ],
      "accounts": [
        {
          "name": "verification",
          "writable": true
        },
        {
          "name": "refund",
          "writable": true,
          "signer": true,
          "address": "verification.rent_recipient"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        },
        {
          "name": "currency",
          "relations": [
            "verification"
          ]
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeRoot",
      "discriminator": [
        212,
        247,
        221,
        30,
        191,
        99,
        217,
        225
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "root",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: immutable original rent payer only."
          ],
          "writable": true,
          "address": "root.rent_recipient"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeRootPath",
      "discriminator": [
        100,
        186,
        115,
        253,
        146,
        133,
        237,
        207
      ],
      "accounts": [
        {
          "name": "currency"
        },
        {
          "name": "membership",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: immutable original rent payer only."
          ],
          "writable": true,
          "address": "membership.authority"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "closeNativeTip",
      "discriminator": [
        14,
        21,
        225,
        62,
        177,
        19,
        12,
        125
      ],
      "accounts": [
        {
          "name": "tipTerms",
          "writable": true
        },
        {
          "name": "refund",
          "docs": [
            "CHECK: exact immutable original payer receives only its rent refund."
          ],
          "writable": true,
          "address": "tip_terms.rent_recipient"
        },
        {
          "name": "currency",
          "relations": [
            "tipTerms"
          ]
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime sysvar authenticates the adjacent epoch prefix."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "collectNativeClaim",
      "discriminator": [
        219,
        144,
        208,
        143,
        98,
        110,
        34,
        9
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "writable": true
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "supply",
          "writable": true,
          "relations": [
            "currency"
          ]
        },
        {
          "name": "tokenGateProgram"
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "currency"
          ]
        },
        {
          "name": "recipient",
          "docs": [
            "CHECK: full32-byte immutable claim recipient determines the token owner."
          ],
          "writable": true,
          "relations": [
            "claim"
          ]
        },
        {
          "name": "destination",
          "docs": [
            "CHECK: the recipient's canonical associated token account for the mint and token program."
          ],
          "writable": true
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "associatedTokenProgram",
          "address": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "collectNativeTip",
      "discriminator": [
        133,
        4,
        135,
        73,
        101,
        12,
        197,
        4
      ],
      "accounts": [
        {
          "name": "payer",
          "signer": true
        },
        {
          "name": "currency",
          "writable": true
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "tipTerms",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  116,
                  105,
                  112,
                  45,
                  118,
                  49
                ]
              },
              {
                "kind": "account",
                "path": "claim"
              }
            ]
          }
        },
        {
          "name": "supply",
          "writable": true,
          "relations": [
            "currency"
          ]
        },
        {
          "name": "tokenGateProgram"
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "currency"
          ]
        },
        {
          "name": "destination",
          "writable": true
        },
        {
          "name": "payeeDestination",
          "writable": true,
          "optional": true
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime sysvar authenticates the adjacent epoch prefix."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "createCurrencyV2",
      "discriminator": [
        127,
        148,
        15,
        162,
        216,
        60,
        182,
        15
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "writable": true
        },
        {
          "name": "mint",
          "docs": [
            "CHECK: initialized/validated by the fixed Gate, then loaded as Mint above."
          ],
          "writable": true
        },
        {
          "name": "supply",
          "docs": [
            "CHECK: the gate CPI initializes and validates its fixed currency-bound PDA;",
            "the handler then loads and checks the actual typed state."
          ],
          "writable": true
        },
        {
          "name": "tokenGateProgram"
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "parameters",
          "type": {
            "defined": {
              "name": "currencyParameters"
            }
          }
        }
      ]
    },
    {
      "name": "createCurrencyV3",
      "discriminator": [
        148,
        220,
        211,
        122,
        197,
        160,
        212,
        228
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "docs": [
            "CHECK: the unchanged create_currency_v2 self-CPI initializes its canonical PDA."
          ],
          "writable": true
        },
        {
          "name": "mint",
          "docs": [
            "CHECK: the existing v2 Gate CPI initializes its versioned mint PDA."
          ],
          "writable": true
        },
        {
          "name": "supply",
          "docs": [
            "CHECK: existing v2 supply initialization validates its canonical PDA."
          ],
          "writable": true
        },
        {
          "name": "airdrop",
          "docs": [
            "CHECK: fixed Gate initializes the new v3 PDA; loaded/validated after CPI."
          ],
          "writable": true
        },
        {
          "name": "tokenGateProgram"
        },
        {
          "name": "tokenProgram"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "miningProgram"
        }
      ],
      "args": [
        {
          "name": "parameters",
          "type": {
            "defined": {
              "name": "currencyParameters"
            }
          }
        },
        {
          "name": "airdropRoot",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        }
      ]
    },
    {
      "name": "fixSeed",
      "discriminator": [
        164,
        58,
        15,
        44,
        251,
        238,
        136,
        207
      ],
      "accounts": [
        {
          "name": "currency",
          "writable": true
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "slotHashes",
          "docs": [
            "CHECK: canonical SlotHashes sysvar identity is enforced; bytes are bounded and parsed above."
          ],
          "address": "SysvarS1otHashes111111111111111111111111111"
        }
      ],
      "args": []
    },
    {
      "name": "initializeVerification",
      "discriminator": [
        128,
        22,
        164,
        95,
        180,
        128,
        48,
        21
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "verification",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  118,
                  101,
                  114,
                  105,
                  102,
                  105,
                  99,
                  97,
                  116,
                  105,
                  111,
                  110
                ]
              },
              {
                "kind": "account",
                "path": "payer"
              },
              {
                "kind": "arg",
                "path": "transcript"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "transcript",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        }
      ]
    },
    {
      "name": "measureModexp",
      "discriminator": [
        18,
        53,
        2,
        227,
        147,
        227,
        49,
        107
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "verification",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "recordCommitment",
      "discriminator": [
        73,
        240,
        201,
        91,
        242,
        96,
        145,
        38
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "commitment",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  99,
                  111,
                  109,
                  109,
                  105,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "epoch"
              },
              {
                "kind": "arg",
                "path": "value"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "value",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        }
      ]
    },
    {
      "name": "recordNativeLeaves",
      "discriminator": [
        195,
        40,
        97,
        191,
        255,
        88,
        206,
        144
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "root",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  114,
                  111,
                  111,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "epoch"
              },
              {
                "kind": "arg",
                "path": "value"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "value",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        },
        {
          "name": "commitments",
          "type": {
            "vec": {
              "array": [
                "u8",
                32
              ]
            }
          }
        }
      ]
    },
    {
      "name": "recordNativeRoot",
      "discriminator": [
        50,
        75,
        192,
        103,
        236,
        180,
        148,
        176
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "epoch",
          "writable": true
        },
        {
          "name": "root",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  114,
                  111,
                  111,
                  116
                ]
              },
              {
                "kind": "account",
                "path": "epoch"
              },
              {
                "kind": "arg",
                "path": "value"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "value",
          "type": {
            "array": [
              "u8",
              32
            ]
          }
        }
      ]
    },
    {
      "name": "registerHelper",
      "discriminator": [
        190,
        255,
        216,
        112,
        18,
        201,
        129,
        125
      ],
      "accounts": [
        {
          "name": "recipient",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency"
        },
        {
          "name": "record",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  104,
                  101,
                  108,
                  112,
                  101,
                  114
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              },
              {
                "kind": "account",
                "path": "recipient"
              },
              {
                "kind": "arg",
                "path": "helper"
              }
            ]
          }
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "helper",
          "type": "pubkey"
        },
        {
          "name": "expires",
          "type": "u64"
        },
        {
          "name": "maxClaims",
          "type": "u64"
        }
      ]
    },
    {
      "name": "revokeHelper",
      "discriminator": [
        104,
        136,
        61,
        110,
        236,
        85,
        192,
        139
      ],
      "accounts": [
        {
          "name": "recipient",
          "writable": true,
          "signer": true,
          "relations": [
            "record"
          ]
        },
        {
          "name": "record",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "softwareMultiply",
      "discriminator": [
        34,
        31,
        53,
        192,
        129,
        198,
        192,
        146
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "verification",
          "writable": true
        }
      ],
      "args": [
        {
          "name": "repetitions",
          "type": "u32"
        }
      ]
    },
    {
      "name": "softwarePrime",
      "discriminator": [
        113,
        141,
        110,
        214,
        78,
        56,
        110,
        180
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "verification",
          "writable": true
        }
      ],
      "args": [
        {
          "name": "rounds",
          "type": "u64"
        }
      ]
    },
    {
      "name": "startEpoch",
      "discriminator": [
        204,
        248,
        232,
        82,
        251,
        45,
        164,
        113
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "writable": true
        },
        {
          "name": "epoch",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  110,
                  97,
                  116,
                  105,
                  118,
                  101,
                  45,
                  101,
                  112,
                  111,
                  99,
                  104
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              },
              {
                "kind": "arg",
                "path": "number"
              }
            ]
          }
        },
        {
          "name": "previousEpoch",
          "optional": true
        },
        {
          "name": "lastSeededEpoch",
          "optional": true
        },
        {
          "name": "slotHashes",
          "docs": [
            "CHECK: canonical retained block hashes establish early seed expiry."
          ],
          "address": "SysvarS1otHashes111111111111111111111111111"
        },
        {
          "name": "systemProgram",
          "address": "11111111111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "number",
          "type": "u64"
        }
      ]
    },
    {
      "name": "verifySoftwareChunk",
      "discriminator": [
        25,
        195,
        53,
        197,
        93,
        217,
        192,
        207
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "verification",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "writeNativeProof",
      "discriminator": [
        109,
        249,
        113,
        65,
        128,
        26,
        224,
        117
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "address": "verification.core.authority"
        },
        {
          "name": "verification",
          "writable": true
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions authenticate the adjacent epoch step."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        },
        {
          "name": "currency",
          "relations": [
            "verification"
          ]
        }
      ],
      "args": [
        {
          "name": "expectedOffset",
          "type": "u64"
        },
        {
          "name": "chunk",
          "type": {
            "vec": "u8"
          }
        }
      ]
    },
    {
      "name": "writeNativeRootPath",
      "discriminator": [
        187,
        138,
        63,
        182,
        194,
        229,
        66,
        185
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "relations": [
            "membership"
          ]
        },
        {
          "name": "currency"
        },
        {
          "name": "membership",
          "writable": true
        },
        {
          "name": "instructions",
          "docs": [
            "CHECK: canonical runtime instructions only."
          ],
          "address": "Sysvar1nstructions1111111111111111111111111"
        }
      ],
      "args": [
        {
          "name": "expectedCursor",
          "type": "u64"
        },
        {
          "name": "siblings",
          "type": {
            "vec": {
              "array": [
                "u8",
                32
              ]
            }
          }
        }
      ]
    },
    {
      "name": "writeVerification",
      "discriminator": [
        216,
        155,
        20,
        82,
        122,
        71,
        46,
        233
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true,
          "relations": [
            "verification"
          ]
        },
        {
          "name": "verification",
          "writable": true
        }
      ],
      "args": [
        {
          "name": "chunk",
          "type": {
            "vec": "u8"
          }
        }
      ]
    }
  ],
  "accounts": [
    {
      "name": "nativeAirdropProofV3",
      "discriminator": [
        31,
        225,
        170,
        249,
        238,
        27,
        174,
        96
      ]
    },
    {
      "name": "nativeAirdropV3",
      "discriminator": [
        4,
        226,
        146,
        193,
        13,
        154,
        67,
        235
      ]
    },
    {
      "name": "nativeClaim",
      "discriminator": [
        159,
        187,
        221,
        14,
        133,
        21,
        106,
        141
      ]
    },
    {
      "name": "nativeCommitment",
      "discriminator": [
        106,
        95,
        182,
        97,
        198,
        191,
        5,
        150
      ]
    },
    {
      "name": "nativeCurrency",
      "discriminator": [
        241,
        28,
        71,
        137,
        34,
        232,
        241,
        183
      ]
    },
    {
      "name": "nativeEpoch",
      "discriminator": [
        152,
        218,
        111,
        225,
        190,
        138,
        146,
        121
      ]
    },
    {
      "name": "nativeHelper",
      "discriminator": [
        201,
        56,
        40,
        190,
        109,
        25,
        102,
        142
      ]
    },
    {
      "name": "nativePdaTipConsent",
      "discriminator": [
        228,
        96,
        226,
        16,
        85,
        34,
        36,
        87
      ]
    },
    {
      "name": "nativePdaWorkConsent",
      "discriminator": [
        131,
        59,
        180,
        29,
        109,
        141,
        170,
        193
      ]
    },
    {
      "name": "nativeRoot",
      "discriminator": [
        22,
        221,
        63,
        207,
        218,
        204,
        110,
        198
      ]
    },
    {
      "name": "nativeRootPath",
      "discriminator": [
        253,
        107,
        114,
        132,
        59,
        59,
        72,
        102
      ]
    },
    {
      "name": "nativeSupply",
      "discriminator": [
        50,
        163,
        86,
        29,
        57,
        50,
        131,
        197
      ]
    },
    {
      "name": "nativeTip",
      "discriminator": [
        157,
        90,
        193,
        237,
        103,
        79,
        14,
        90
      ]
    },
    {
      "name": "nativeVerification",
      "discriminator": [
        187,
        233,
        214,
        72,
        176,
        107,
        68,
        244
      ]
    },
    {
      "name": "verification",
      "discriminator": [
        230,
        33,
        140,
        88,
        132,
        240,
        116,
        178
      ]
    }
  ],
  "events": [
    {
      "name": "nativeAdvanceSkipped",
      "discriminator": [
        41,
        4,
        51,
        203,
        176,
        102,
        208,
        208
      ]
    },
    {
      "name": "nativeLeavesRecorded",
      "discriminator": [
        203,
        238,
        33,
        192,
        214,
        241,
        12,
        71
      ]
    },
    {
      "name": "nativeRootRecorded",
      "discriminator": [
        55,
        182,
        208,
        111,
        59,
        201,
        82,
        189
      ]
    },
    {
      "name": "nativeTipCollected",
      "discriminator": [
        246,
        28,
        18,
        35,
        56,
        75,
        210,
        12
      ]
    },
    {
      "name": "nativeTipVerified",
      "discriminator": [
        173,
        45,
        152,
        49,
        49,
        141,
        218,
        64
      ]
    }
  ],
  "errors": [
    {
      "code": 6000,
      "name": "invalidLength"
    },
    {
      "code": 6001,
      "name": "alreadyVerified"
    },
    {
      "code": 6002,
      "name": "invalidOperand"
    },
    {
      "code": 6003,
      "name": "invalidPrime"
    },
    {
      "code": 6004,
      "name": "invalidProof"
    },
    {
      "code": 6005,
      "name": "modexpProbeDisabled"
    },
    {
      "code": 6006,
      "name": "invalidConfiguration"
    },
    {
      "code": 6007,
      "name": "wrongDomain"
    },
    {
      "code": 6008,
      "name": "wrongWindow"
    },
    {
      "code": 6009,
      "name": "seedUnavailable"
    },
    {
      "code": 6010,
      "name": "commitmentMissing"
    },
    {
      "code": 6011,
      "name": "duplicateClaim"
    },
    {
      "code": 6012,
      "name": "notFinal"
    },
    {
      "code": 6013,
      "name": "supplyExceeded"
    },
    {
      "code": 6014,
      "name": "integerOverflow"
    },
    {
      "code": 6015,
      "name": "clockOutOfRange"
    },
    {
      "code": 6016,
      "name": "tokenConservation"
    },
    {
      "code": 6017,
      "name": "epochAdvanceRequired"
    },
    {
      "code": 6018,
      "name": "tipAboveMaximum"
    },
    {
      "code": 6019,
      "name": "tipNotAuthorized"
    },
    {
      "code": 6020,
      "name": "invalidTipRoute"
    },
    {
      "code": 6021,
      "name": "invalidPdaTipConsent"
    },
    {
      "code": 6022,
      "name": "helperNotAuthorized"
    },
    {
      "code": 6023,
      "name": "helperExpired"
    },
    {
      "code": 6024,
      "name": "helperQuotaExhausted"
    },
    {
      "code": 6025,
      "name": "helperTermsInvalid"
    }
  ],
  "types": [
    {
      "name": "currencyParameters",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "identity",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "genesis",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "name",
            "type": {
              "array": [
                "u8",
                64
              ]
            }
          },
          {
            "name": "symbol",
            "type": {
              "array": [
                "u8",
                16
              ]
            }
          },
          {
            "name": "modulus",
            "type": {
              "array": [
                "u8",
                256
              ]
            }
          },
          {
            "name": "decimals",
            "type": "u8"
          },
          {
            "name": "epochBudget",
            "type": "u64"
          },
          {
            "name": "eraLength",
            "type": "u64"
          },
          {
            "name": "squarings",
            "type": "u64"
          },
          {
            "name": "workWindow",
            "type": "u64"
          },
          {
            "name": "proofWindow",
            "type": "u64"
          },
          {
            "name": "earliestStart",
            "type": "u64"
          },
          {
            "name": "airdropCeiling",
            "type": "u64"
          }
        ]
      }
    },
    {
      "name": "nativeAdvanceSkipped",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "u64"
          },
          {
            "name": "reason",
            "docs": [
              "1: missing/zero starting hash; 2: unreadable/malformed retained history."
            ],
            "type": "u8"
          }
        ]
      }
    },
    {
      "name": "nativeAirdropProofV3",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "authority",
            "type": "pubkey"
          },
          {
            "name": "airdrop",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "genesis",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "root",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "node",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "transcript",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "amount",
            "type": "u64"
          },
          {
            "name": "position",
            "type": "u64"
          },
          {
            "name": "depth",
            "type": "u8"
          },
          {
            "name": "processed",
            "type": "u8"
          },
          {
            "name": "initialized",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                4
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeAirdropV3",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "supply",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "genesis",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "root",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "ceiling",
            "type": "u64"
          },
          {
            "name": "airdroppedTotal",
            "type": "u64"
          },
          {
            "name": "decimals",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                6
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeClaim",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "admitted",
            "type": "u64"
          },
          {
            "name": "collected",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeCommitment",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "value",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "registered",
            "type": "u64"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeCurrency",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "founder",
            "type": "pubkey"
          },
          {
            "name": "identity",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "genesis",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "supply",
            "type": "pubkey"
          },
          {
            "name": "name",
            "type": {
              "array": [
                "u8",
                64
              ]
            }
          },
          {
            "name": "symbol",
            "type": {
              "array": [
                "u8",
                16
              ]
            }
          },
          {
            "name": "modulus",
            "type": {
              "array": [
                "u8",
                256
              ]
            }
          },
          {
            "name": "epochBudget",
            "type": "u64"
          },
          {
            "name": "eraLength",
            "type": "u64"
          },
          {
            "name": "squarings",
            "type": "u64"
          },
          {
            "name": "workWindow",
            "type": "u64"
          },
          {
            "name": "proofWindow",
            "type": "u64"
          },
          {
            "name": "earliestStart",
            "type": "u64"
          },
          {
            "name": "airdropCeiling",
            "type": "u64"
          },
          {
            "name": "minedLifetime",
            "type": "u64"
          },
          {
            "name": "minedTotal",
            "type": "u64"
          },
          {
            "name": "latestEpoch",
            "type": "u64"
          },
          {
            "name": "seededCount",
            "type": "u64"
          },
          {
            "name": "lastSeededEpoch",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "decimals",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                6
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeEpoch",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "number",
            "type": "u64"
          },
          {
            "name": "startSlot",
            "type": "u64"
          },
          {
            "name": "startTime",
            "type": "u64"
          },
          {
            "name": "commitDeadline",
            "type": "u64"
          },
          {
            "name": "proofDeadline",
            "type": "u64"
          },
          {
            "name": "budget",
            "type": "u64"
          },
          {
            "name": "count",
            "type": "u64"
          },
          {
            "name": "collectedCount",
            "type": "u64"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "seed",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "digest",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "previousSeed",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "previousDigest",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeHelper",
      "docs": [
        "A recipient's authorization of one fee-paying helper key (see `instructions::helper`)."
      ],
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "helper",
            "type": "pubkey"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "maxClaims",
            "type": "u64"
          },
          {
            "name": "used",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeLeavesRecorded",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "root",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "commitments",
            "type": {
              "vec": {
                "array": [
                  "u8",
                  32
                ]
              }
            }
          }
        ]
      }
    },
    {
      "name": "nativePdaTipConsent",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "binding",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "controller",
            "type": "pubkey"
          },
          {
            "name": "slot",
            "type": "u64"
          },
          {
            "name": "timestamp",
            "type": "u64"
          },
          {
            "name": "instructionIndex",
            "type": "u16"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                5
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativePdaWorkConsent",
      "docs": [
        "Immutable runtime recipient authorization. This never grants admission/mint."
      ],
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "controller",
            "type": "pubkey"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "authorization",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "seed",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "number",
            "type": "u64"
          },
          {
            "name": "proofDeadline",
            "type": "u64"
          },
          {
            "name": "createdSlot",
            "type": "u64"
          },
          {
            "name": "createdTime",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeRoot",
      "docs": [
        "Root records occupy a distinct namespace/kind from direct commitments."
      ],
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "value",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "registered",
            "type": "u64"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeRootPath",
      "docs": [
        "Ordered, full-depth membership transport bound to actual verified work."
      ],
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "verification",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "authority",
            "type": "pubkey"
          },
          {
            "name": "root",
            "type": "pubkey"
          },
          {
            "name": "rootValue",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "commitment",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "binding",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "pathHash",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "siblings",
            "type": {
              "array": [
                {
                  "array": [
                    "u8",
                    32
                  ]
                },
                24
              ]
            }
          },
          {
            "name": "position",
            "type": "u64"
          },
          {
            "name": "length",
            "type": "u64"
          },
          {
            "name": "cursor",
            "type": "u64"
          },
          {
            "name": "tip",
            "type": "u64"
          },
          {
            "name": "payee",
            "type": "pubkey"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "ready",
            "type": "u8"
          },
          {
            "name": "payeePresent",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                5
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeRootRecorded",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "root",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "digest",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeSupply",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "mint",
            "type": "pubkey"
          },
          {
            "name": "epochBudget",
            "type": "u64"
          },
          {
            "name": "workWindow",
            "type": "u64"
          },
          {
            "name": "eraLength",
            "type": "u64"
          },
          {
            "name": "earliestStart",
            "type": "u64"
          },
          {
            "name": "airdropCeiling",
            "type": "u64"
          },
          {
            "name": "minedLifetime",
            "type": "u64"
          },
          {
            "name": "minedTotal",
            "type": "u64"
          },
          {
            "name": "decimals",
            "type": "u8"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                6
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeTip",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "claim",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "paidTo",
            "type": "pubkey"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "tip",
            "type": "u64"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "settled",
            "type": "u64"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          }
        ]
      }
    },
    {
      "name": "nativeTipCollected",
      "docs": [
        "A tipped claim was collected.",
        "",
        "Accounting: `recipient_paid + tip_paid` is always the whole reward minted.",
        "`recipient_paid` is the **principal** (reward less the paid tip), not",
        "necessarily the amount credited to the recipient's account:",
        "* `paid_to != recipient`: the recipient's account is credited `recipient_paid`",
        "  and `paid_to`'s account `tip_paid`;",
        "* `paid_to == recipient` (self-tip): the recipient's account is credited the",
        "  whole reward, `recipient_paid + tip_paid`, in one mint.",
        "",
        "Net credit to the recipient = `recipient_paid + (paid_to == recipient ? tip_paid : 0)`."
      ],
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "recipientPaid",
            "docs": [
              "The principal: reward less the paid tip. See the struct docs for the self-tip case."
            ],
            "type": "u64"
          },
          {
            "name": "tipPaid",
            "docs": [
              "The tip, capped at the reward; credited to `paid_to` (the recipient on a self-tip)."
            ],
            "type": "u64"
          },
          {
            "name": "paidTo",
            "type": "pubkey"
          },
          {
            "name": "collector",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "nativeTipVerified",
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "tip",
            "type": "u64"
          },
          {
            "name": "paidTo",
            "type": "pubkey"
          },
          {
            "name": "submitter",
            "type": "pubkey"
          }
        ]
      }
    },
    {
      "name": "nativeVerification",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "core",
            "type": {
              "defined": {
                "name": "verification"
              }
            }
          },
          {
            "name": "currency",
            "type": "pubkey"
          },
          {
            "name": "epoch",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "seed",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "number",
            "type": "u64"
          },
          {
            "name": "expires",
            "type": "u64"
          },
          {
            "name": "sequence",
            "type": "u64"
          },
          {
            "name": "rentRecipient",
            "type": "pubkey"
          },
          {
            "name": "hint",
            "type": "u16"
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                5
              ]
            }
          }
        ]
      }
    },
    {
      "name": "verification",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "authority",
            "type": "pubkey"
          },
          {
            "name": "length",
            "type": "u64"
          },
          {
            "name": "verified",
            "type": "u64"
          },
          {
            "name": "data",
            "type": {
              "array": [
                "u8",
                1168
              ]
            }
          },
          {
            "name": "softwareResult",
            "type": {
              "array": [
                "u8",
                256
              ]
            }
          },
          {
            "name": "transcript",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          },
          {
            "name": "bump",
            "type": "u8"
          },
          {
            "name": "padding",
            "type": {
              "array": [
                "u8",
                7
              ]
            }
          },
          {
            "name": "phase",
            "type": "u64"
          },
          {
            "name": "nextRound",
            "type": "u64"
          },
          {
            "name": "processedBits",
            "type": "u64"
          },
          {
            "name": "accumulator",
            "type": {
              "array": [
                "u8",
                256
              ]
            }
          },
          {
            "name": "firstPower",
            "type": {
              "array": [
                "u8",
                256
              ]
            }
          },
          {
            "name": "residual",
            "type": {
              "array": [
                "u8",
                32
              ]
            }
          }
        ]
      }
    }
  ],
  "constants": [
    {
      "name": "nativeProofBytes",
      "type": "u64",
      "value": "1168"
    },
    {
      "name": "nativeProofSteps",
      "type": "u64",
      "value": "56"
    },
    {
      "name": "nativeProofStepComputeUnits",
      "type": "u64",
      "value": "1300000"
    }
  ]
};
