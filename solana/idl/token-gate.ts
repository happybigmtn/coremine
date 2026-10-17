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
    }
  ],
  "types": [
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
