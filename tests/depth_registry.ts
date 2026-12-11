import * as anchor from "@coral-xyz/anchor";
import { assert } from "chai";

const TOKEN_PROGRAM_ID = new anchor.web3.PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
// scripts/build-program.sh sets STRICT_MINT to match the feature set of the program under test.
const STRICT_MINT = process.env.STRICT_MINT !== "false";

describe("depth_registry", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.depthRegistry as anchor.Program;
  const authority = provider.wallet.publicKey;
  const [config] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("config")], program.programId);

  async function createMintAccount(): Promise<anchor.web3.Keypair> {
    const mint = anchor.web3.Keypair.generate();
    const lamports = await provider.connection.getMinimumBalanceForRentExemption(0);
    const instruction = anchor.web3.SystemProgram.createAccount({ fromPubkey: authority, newAccountPubkey: mint.publicKey, lamports, space: 0, programId: TOKEN_PROGRAM_ID });
    await provider.sendAndConfirm(new anchor.web3.Transaction().add(instruction), [mint]);
    return mint;
  }

  function args(slot: number, haircutBps: [number, number, number, number] = [100, 100, 200, 300]) {
    return { updatedSlot: new anchor.BN(slot), updatedUnix: new anchor.BN(slot), spotPriceMicroUsd: new anchor.BN(1), haircutBps, maxCleanExitUsd: new anchor.BN(1), confidence: 90, flags: 0 };
  }

  function depthFor(mint: anchor.web3.PublicKey) { return anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("depth"), mint.toBuffer()], program.programId)[0]; }
  async function expectRejected(action: () => Promise<unknown>, text: string) { try { await action(); assert.fail(`expected ${text}`); } catch (error) { assert.include(String(error), text); } }

  it("initializes config and creates depth", async () => {
    await program.methods.initializeConfig().accounts({ config, authority, systemProgram: anchor.web3.SystemProgram.programId }).rpc();
    const mint = await createMintAccount();
    await program.methods.upsertDepth(args(1)).accounts({ config, authority, tokenDepth: depthFor(mint.publicKey), mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).rpc();
    assert.isTrue(depthFor(mint.publicKey) !== mint.publicKey);
  });

  it("stores version as u64 and increments it", async () => {
    const mint = await createMintAccount();
    const depth = depthFor(mint.publicKey);
    const accounts = { config, authority, tokenDepth: depth, mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId };
    await program.methods.upsertDepth(args(30)).accounts(accounts).rpc();
    await program.methods.upsertDepth(args(31)).accounts(accounts).rpc();
    const stored = await (program.account as Record<string, { fetch(address: anchor.web3.PublicKey): Promise<{ version: anchor.BN }> }>).tokenDepth.fetch(depth);
    assert.strictEqual(stored.version.toString(), "2");
  });

  it(STRICT_MINT ? "strict mint rejects a mint not owned by a token program" : "devnet mode mirrors a mint address that does not exist on this cluster", async () => {
    const mainnetMint = anchor.web3.Keypair.generate().publicKey;
    const depth = depthFor(mainnetMint);
    const send = () => program.methods.upsertDepth(args(40)).accounts({ config, authority, tokenDepth: depth, mint: mainnetMint, systemProgram: anchor.web3.SystemProgram.programId }).rpc();
    if (STRICT_MINT) {
      await expectRejected(send, "InvalidMintOwner");
      assert.isNull(await provider.connection.getAccountInfo(depth));
    } else {
      await send();
      const stored = await (program.account as Record<string, { fetch(address: anchor.web3.PublicKey): Promise<{ mint: anchor.web3.PublicKey }> }>).tokenDepth.fetch(depth);
      assert.strictEqual(stored.mint.toBase58(), mainnetMint.toBase58());
    }
  });

  it("updates depth and rejects an unauthorized signer", async () => {
    const mint = await createMintAccount();
    const depth = depthFor(mint.publicKey);
    await program.methods.upsertDepth(args(2)).accounts({ config, authority, tokenDepth: depth, mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).rpc();
    const attacker = anchor.web3.Keypair.generate();
    await expectRejected(() => program.methods.upsertDepth(args(3)).accounts({ config, authority: attacker.publicKey, tokenDepth: depth, mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).signers([attacker]).rpc(), "Unauthorized");
  });

  it("rejects invalid curves, spot prices, and older slots", async () => {
    const mint = await createMintAccount();
    const accounts = { config, authority, tokenDepth: depthFor(mint.publicKey), mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId };
    await expectRejected(() => program.methods.upsertDepth(args(10, [300, 200, 400, 500])).accounts(accounts).rpc(), "DecreasingHaircut");
    await expectRejected(() => program.methods.upsertDepth({ ...args(10), spotPriceMicroUsd: new anchor.BN(0) }).accounts(accounts).rpc(), "InvalidSpotPrice");
    await program.methods.upsertDepth(args(10)).accounts(accounts).rpc();
    await expectRejected(() => program.methods.upsertDepth(args(9)).accounts(accounts).rpc(), "OlderSlot");
  });

  it("rotates authority and rejects a mismatched PDA", async () => {
    const mint = await createMintAccount();
    const otherMint = await createMintAccount();
    const nextAuthority = anchor.web3.Keypair.generate();
    const wrongDepth = depthFor(otherMint.publicKey);
    await expectRejected(() => program.methods.upsertDepth(args(20)).accounts({ config, authority, tokenDepth: wrongDepth, mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).rpc(), "ConstraintSeeds");
    await program.methods.setAuthority(nextAuthority.publicKey).accounts({ config, authority }).rpc();
    await expectRejected(() => program.methods.upsertDepth(args(21)).accounts({ config, authority, tokenDepth: depthFor(mint.publicKey), mint: mint.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).rpc(), "Unauthorized");
    // Hand authority back so later suites on the same validator can write depth.
    await program.methods.setAuthority(authority).accounts({ config, authority: nextAuthority.publicKey }).signers([nextAuthority]).rpc();
  });
});
