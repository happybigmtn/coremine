/**
 * Program IDL in camelCase format in order to be used in JS/TS.
 *
 * Note that this is only a type helper and is not the actual IDL. The original
 * IDL can be found at `target/idl/coremine_token_gate.json`.
 */
export type CoremineTokenGate = {
  "address": "3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs",
  "metadata": {
    "name": "coremineTokenGate",
    "version": "0.1.0",
    "spec": "0.1.0"
  },
  "instructions": [
    {
      "name": "appendAirdropProofV3",
      "discriminator": [
        108,
        233,
        247,
        18,
        64,
        245,
        2,
        4
      ],
      "accounts": [
        {
          "name": "authority",
          "signer": true
        },
        {
          "name": "airdrop"
        },
        {
          "name": "proof",
          "writable": true
        }
      ],
      "args": [
        {
          "name": "expectedOffset",
          "type": "u8"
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
      "name": "beginAirdropProofV3",
      "discriminator": [
        185,
        135,
        168,
        139,
        25,
        141,
        130,
        106
      ],
      "accounts": [
        {
          "name": "authority",
          "writable": true,
          "signer": true
        },
        {
          "name": "airdrop"
        },
        {
          "name": "proof",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  97,
                  105,
                  114,
                  100,
                  114,
                  111,
                  112,
                  45,
                  112,
                  114,
                  111,
                  111,
                  102,
                  45,
                  118,
                  51
                ]
              },
              {
                "kind": "account",
                "path": "airdrop"
              },
              {
                "kind": "account",
                "path": "authority"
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
          "name": "depth",
          "type": "u8"
        },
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
      "name": "claimAirdropV3",
      "discriminator": [
        99,
        73,
        191,
        214,
        199,
        76,
        31,
        239
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "signer": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "supply",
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
                  115,
                  117,
                  112,
                  112,
                  108,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "airdrop",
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
                  97,
                  105,
                  114,
                  100,
                  114,
                  111,
                  112,
                  45,
                  118,
                  51
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "claim",
          "writable": true,
          "pda": {
            "seeds": [
              {
                "kind": "const",
                "value": [
                  97,
                  105,
                  114,
                  100,
                  114,
                  111,
                  112,
                  45,
                  99,
                  108,
                  97,
                  105,
                  109,
                  45,
                  118,
                  51
                ]
              },
              {
                "kind": "account",
                "path": "airdrop"
              },
              {
                "kind": "arg",
                "path": "recipientAddress"
              }
            ]
          }
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "destination",
          "writable": true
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
      "name": "claimStagedAirdropV3",
      "discriminator": [
        147,
        4,
        61,
        130,
        158,
        130,
        36,
        178
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "signer": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "supply",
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
                  115,
                  117,
                  112,
                  112,
                  108,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "airdrop",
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
                  97,
                  105,
                  114,
                  100,
                  114,
                  111,
                  112,
                  45,
                  118,
                  51
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "proof"
        },
        {
          "name": "claim",
          "writable": true
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "destination",
          "writable": true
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
      "name": "closeAirdropProofV3",
      "discriminator": [
        45,
        109,
        38,
        74,
        105,
        165,
        138,
        135
      ],
      "accounts": [
        {
          "name": "authority",
          "writable": true,
          "signer": true,
          "relations": [
            "proof"
          ]
        },
        {
          "name": "proof",
          "writable": true
        }
      ],
      "args": []
    },
    {
      "name": "initializeAirdropV3",
      "discriminator": [
        254,
        167,
        58,
        231,
        231,
        119,
        56,
        249
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "signer": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "supply",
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
                  115,
                  117,
                  112,
                  112,
                  108,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "mint",
          "relations": [
            "supply"
          ]
        },
        {
          "name": "airdrop",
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
                  97,
                  105,
                  114,
                  100,
                  114,
                  111,
                  112,
                  45,
                  118,
                  51
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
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
        }
      ]
    },
    {
      "name": "initializeSupplyV2",
      "discriminator": [
        50,
        227,
        177,
        59,
        22,
        84,
        130,
        31
      ],
      "accounts": [
        {
          "name": "payer",
          "writable": true,
          "signer": true
        },
        {
          "name": "currency",
          "signer": true,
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
                  117,
                  114,
                  114,
                  101,
                  110,
                  99,
                  121
                ]
              },
              {
                "kind": "arg",
                "path": "founder"
              },
              {
                "kind": "arg",
                "path": "identity"
              }
            ],
            "program": {
              "kind": "const",
              "value": [
                220,
                181,
                16,
                229,
                188,
                42,
                170,
                90,
                191,
                18,
                50,
                100,
                235,
                230,
                196,
                157,
                149,
                110,
                82,
                117,
                154,
                33,
                108,
                144,
                231,
                162,
                239,
                44,
                252,
                15,
                238,
                19
              ]
            }
          }
        },
        {
          "name": "supply",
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
                  115,
                  117,
                  112,
                  112,
                  108,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "mint",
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
                  109,
                  105,
                  110,
                  116,
                  45,
                  118,
                  50
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              },
              {
                "kind": "arg",
                "path": "genesis"
              }
            ]
          }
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
          "name": "schedule",
          "type": {
            "defined": {
              "name": "supplySchedule"
            }
          }
        }
      ]
    },
    {
      "name": "mintMined",
      "discriminator": [
        219,
        252,
        126,
        241,
        63,
        187,
        78,
        193
      ],
      "accounts": [
        {
          "name": "currency",
          "signer": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "supply",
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
                  115,
                  117,
                  112,
                  112,
                  108,
                  121
                ]
              },
              {
                "kind": "account",
                "path": "currency"
              }
            ]
          }
        },
        {
          "name": "mint",
          "writable": true,
          "relations": [
            "supply"
          ]
        },
        {
          "name": "destination",
          "writable": true
        },
        {
          "name": "tokenProgram"
        }
      ],
      "args": [
        {
          "name": "amount",
          "type": "u64"
        }
      ]
    }
  ],
  "accounts": [
    {
      "name": "nativeAirdropClaimV3",
      "discriminator": [
        129,
        159,
        92,
        92,
        206,
        200,
        145,
        144
      ]
    },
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
    }
  ],
  "errors": [
    {
      "code": 6000,
      "name": "invalidSchedule"
    },
    {
      "code": 6001,
      "name": "arithmeticOverflow"
    },
    {
      "code": 6002,
      "name": "beforeFirstWindow"
    },
    {
      "code": 6003,
      "name": "aboveCeiling"
    },
    {
      "code": 6004,
      "name": "conservation"
    },
    {
      "code": 6005,
      "name": "wrongDomain"
    },
    {
      "code": 6006,
      "name": "airdropClosed"
    },
    {
      "code": 6007,
      "name": "airdropAlreadyClaimed"
    },
    {
      "code": 6008,
      "name": "airdropNotEntitled"
    },
    {
      "code": 6009,
      "name": "airdropProofSequence"
    },
    {
      "code": 6010,
      "name": "airdropProofIncomplete"
    },
    {
      "code": 6011,
      "name": "airdropProofChunk"
    }
  ],
  "types": [
    {
      "name": "nativeAirdropClaimV3",
      "serialization": "bytemuck",
      "repr": {
        "kind": "c"
      },
      "type": {
        "kind": "struct",
        "fields": [
          {
            "name": "airdrop",
            "type": "pubkey"
          },
          {
            "name": "recipient",
            "type": "pubkey"
          },
          {
            "name": "amount",
            "type": "u64"
          },
          {
            "name": "claimed",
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
      "name": "supplySchedule",
      "type": {
        "kind": "struct",
        "fields": [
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
            "name": "decimals",
            "type": "u8"
          }
        ]
      }
    }
  ]
};
