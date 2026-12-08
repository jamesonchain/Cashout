import { Skeleton } from "@/app/components/shared";

/** Matches the final layout: header, payslip card, trapped strip, table. */
export default function WalletLoading() {
  return (
    <main className="wallet-page" aria-busy="true" aria-label="Loading the wallet payslip">
      <header className="wallet-header">
        <Skeleton width="120px" />
        <Skeleton className="sk-title" width="min(520px, 80%)" />
        <Skeleton width="260px" />
      </header>
      <section className="payslip">
        <div className="payslip-head"><Skeleton width="140px" /><Skeleton width="90px" /></div>
        <div className="payslip-body">
          <div className="payslip-lines">
            <Skeleton width="70%" /><Skeleton width="62%" /><Skeleton width="66%" /><Skeleton width="58%" />
          </div>
          <div className="payslip-total"><Skeleton width="90px" /><Skeleton className="sk-number" width="min(360px, 90%)" /></div>
        </div>
      </section>
      <section className="trapped">
        <Skeleton width="140px" />
        <div className="trapped-grid">{[0, 1, 2].map((key) => <div className="trapped-card" key={key}><Skeleton width="60%" /><Skeleton width="40%" /></div>)}</div>
      </section>
      <section className="positions">
        {[0, 1, 2, 3, 4].map((key) => <div className="position-row sk-row" key={key}><Skeleton width="80%" /><Skeleton width="60%" /><Skeleton width="60%" /><Skeleton width="40%" /><Skeleton width="50%" /></div>)}
      </section>
      <p className="sr-only">Reading holdings from Solana and prices from CoinGecko. Large wallets can take a few seconds.</p>
    </main>
  );
}
