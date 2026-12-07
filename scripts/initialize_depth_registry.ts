import * as anchor from "@coral-xyz/anchor";

const programId = new anchor.web3.PublicKey("4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ");
const provider = anchor.AnchorProvider.env();
anchor.setProvider(provider);
const program = anchor.workspace.depthRegistry as anchor.Program;
const [config] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("config")], programId);

async function main(): Promise<void> {
  const existing = await provider.connection.getAccountInfo(config);
  if (existing) {
    console.log(`config already initialized: ${config.toBase58()}`);
    return;
  }
  const signature = await program.methods
    .initializeConfig()
    .accounts({
      config,
      authority: provider.wallet.publicKey,
      systemProgram: anchor.web3.SystemProgram.programId,
    })
    .rpc();
  console.log(`config initialized: ${config.toBase58()}`);
  console.log(`signature: ${signature}`);
}

main().catch((error: unknown) => {
  console.error(error);
  process.exitCode = 1;
});
