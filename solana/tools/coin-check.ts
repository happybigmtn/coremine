// Read-only: checks a deployed coin's mint against the game kit's expectations and prints
// its supply, and optionally an owner's balance. Signs and sends nothing.
//   node --import tsx tools/coin-check.ts [--rpc <url>] [--owner <address>] [--coin r3|r2]
import { parseArgs } from "node:util";
import { address, createSolanaRpc } from "@solana/kit";
import { COREMINE_DEVNET, COREMINE_DEVNET_R2, formatBaseUnits, playerBalance, rpcAccountReader, verifyCoin } from "../client/game-kit.js";

const { values } = parseArgs({ options: { rpc: { type: "string", default: "https://api.devnet.solana.com" },
  owner: { type: "string" }, coin: { type: "string", default: "r3" } } });
if (values.coin !== "r3" && values.coin !== "r2") throw new Error("--coin is r3 (the games' coin) or r2 (history)");
const coin = values.coin === "r2" ? COREMINE_DEVNET_R2 : COREMINE_DEVNET;
const read = rpcAccountReader(createSolanaRpc(values.rpc!));
const mint = await verifyCoin(read, coin);
const report: Record<string, unknown> = { cluster: coin.cluster, mint: coin.mint, symbol: coin.symbol,
  decimals: mint.decimals, mintAuthority: mint.mintAuthority, supply: formatBaseUnits(mint.supply, mint.decimals) };
if (values.owner) report.balance = formatBaseUnits(await playerBalance(read, coin, address(values.owner)), coin.decimals);
process.stdout.write(JSON.stringify(report) + "\n");
