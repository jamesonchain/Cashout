import * as anchor from "@coral-xyz/anchor";
import { assert } from "chai";

const TOKEN_PROGRAM_ID = new anchor.web3.PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const DECIMALS = 6;

describe("guarded_vault", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const vaultProgram = anchor.workspace.guardedVault as anchor.Program;
  const registry = anchor.workspace.depthRegistry as anchor.Program;
  const authority = provider.wallet.publicKey;
  const system = anchor.web3.SystemProgram.programId;
  const [config] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("config")], registry.programId);
  const depthFor = (mint: anchor.web3.PublicKey) => anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("depth"), mint.toBuffer()], registry.programId)[0];
  const vaultFor = (mint: anchor.web3.PublicKey) => anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("vault"), mint.toBuffer()], vaultProgram.programId)[0];
  const positionFor = (vault: anchor.web3.PublicKey, owner: anchor.web3.PublicKey) => anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("position"), vault.toBuffer(), owner.toBuffer()], vaultProgram.programId)[0];
  const tokens = (whole: number) => new anchor.BN(whole).mul(new anchor.BN(10 ** DECIMALS));

  async function expectRejected(action: () => Promise<unknown>, text: string) {
    try { await action(); assert.fail(`expected ${text}`); } catch (error) { assert.include(String(error), text); }
  }

  /** A real SPL mint: 82 byte account owned by the token program, initialized with InitializeMint2. */
  async function createMint(): Promise<anchor.web3.PublicKey> {
    const mint = anchor.web3.Keypair.generate();
    const lamports = await provider.connection.getMinimumBalanceForRentExemption(82);
    const init = new anchor.web3.TransactionInstruction({
      programId: TOKEN_PROGRAM_ID,
      keys: [{ pubkey: mint.publicKey, isSigner: false, isWritable: true }],
      data: Buffer.concat([Buffer.from([20, DECIMALS]), authority.toBuffer(), Buffer.from([0])]),
    });
    const transaction = new anchor.web3.Transaction()
      .add(anchor.web3.SystemProgram.createAccount({ fromPubkey: authority, newAccountPubkey: mint.publicKey, lamports, space: 82, programId: TOKEN_PROGRAM_ID }))
      .add(init);
    await provider.sendAndConfirm(transaction, [mint]);
    return mint.publicKey;
  }

  async function writeDepth(mint: anchor.web3.PublicKey, maxCleanExitUsd: number, updatedUnix: number) {
    const slot = await provider.connection.getSlot();
    await registry.methods
      .upsertDepth({ updatedSlot: new anchor.BN(slot), updatedUnix: new anchor.BN(updatedUnix), spotPriceMicroUsd: new anchor.BN(1_000_000), haircutBps: [10, 20, 30, 40], maxCleanExitUsd: new anchor.BN(maxCleanExitUsd), confidence: 90, flags: 0 })
      .accounts({ config, authority, tokenDepth: depthFor(mint), mint, systemProgram: system })
      .rpc();
  }

  async function chainNow(): Promise<number> {
    const slot = await provider.connection.getSlot();
    return (await provider.connection.getBlockTime(slot)) ?? Math.floor(Date.now() / 1000);
  }

  function deposit(mint: anchor.web3.PublicKey, amount: anchor.BN, decimals = DECIMALS, depth = depthFor(mint)) {
    const vault = vaultFor(mint);
    return vaultProgram.methods.deposit(amount, decimals).accounts({ vault, mint, depth, position: positionFor(vault, authority), depositor: authority, systemProgram: system }).rpc();
  }

  let mint: anchor.web3.PublicKey;

  before(async () => {
    if (!(await provider.connection.getAccountInfo(config))) {
      await registry.methods.initializeConfig().accounts({ config, authority, systemProgram: system }).rpc();
    }
    mint = await createMint();
    // $1 spot, $500 max clean exit, written now.
    await writeDepth(mint, 500, await chainNow());
    await vaultProgram.methods.initializeVault(new anchor.BN(3600)).accounts({ vault: vaultFor(mint), mint, authority, systemProgram: system }).rpc();
  });

  it("accepts a deposit within the max clean exit and records the position", async () => {
    await deposit(mint, tokens(400));
    const position = await (vaultProgram.account as Record<string, { fetch(address: anchor.web3.PublicKey): Promise<{ amount: anchor.BN }> }>).position.fetch(positionFor(vaultFor(mint), authority));
    assert.strictEqual(position.amount.toString(), tokens(400).toString());
  });

  it("refuses a deposit worth more than the max clean exit", async () => {
    await expectRejected(() => deposit(mint, tokens(600)), "DepositTooLarge");
    await deposit(mint, tokens(500));
  });

  it("refuses decimals that do not match the mint", async () => {
    await expectRejected(() => deposit(mint, tokens(1), 9), "DecimalsMismatch");
  });

  it("refuses another mint's depth account", async () => {
    const other = await createMint();
    await writeDepth(other, 1_000_000, await chainNow());
    await expectRejected(() => deposit(mint, tokens(1), DECIMALS, depthFor(other)), "ConstraintSeeds");
  });

  it("refuses stale depth", async () => {
    // Depth goes stale when nobody refreshes it. The registry refuses to move a record back in
    // time, so the stale record belongs to a mint whose only update is two hours old.
    const quiet = await createMint();
    await writeDepth(quiet, 500, (await chainNow()) - 7_200);
    await vaultProgram.methods.initializeVault(new anchor.BN(3600)).accounts({ vault: vaultFor(quiet), mint: quiet, authority, systemProgram: system }).rpc();
    await expectRejected(() => deposit(quiet, tokens(1)), "StaleDepth");
  });
});
