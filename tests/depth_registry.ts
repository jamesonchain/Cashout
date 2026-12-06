import * as anchor from "@coral-xyz/anchor";
import { assert } from "chai";

describe("depth_registry", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.depthRegistry as anchor.Program;

  it("rejects an unauthorized depth update", async () => {
    const [config] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("config")], program.programId);
    await program.methods.initializeConfig().accounts({ config, authority: provider.wallet.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).rpc();
    const attacker = anchor.web3.Keypair.generate();
    const mint = anchor.web3.Keypair.generate().publicKey;
    const [tokenDepth] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("depth"), mint.toBuffer()], program.programId);
    let rejected = false;
    try {
      await program.methods.upsertDepth({ updatedSlot: new anchor.BN(1), updatedUnix: new anchor.BN(1), spotPriceMicroUsd: new anchor.BN(1), haircutBps: [100, 100, 100, 100], maxCleanExitUsd: new anchor.BN(1), confidence: 90, flags: new anchor.BN(0) }).accounts({ config, authority: attacker.publicKey, tokenDepth, mint, systemProgram: anchor.web3.SystemProgram.programId }).signers([attacker]).rpc();
    } catch (error) {
      rejected = String(error).includes("Unauthorized") || String(error).includes("2000");
    }
    assert.isTrue(rejected, "an attacker must not update registry depth");
  });
});
