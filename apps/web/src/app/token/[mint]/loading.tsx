import { Skeleton } from "@/app/components/shared";

export default function TokenLoading() {
  return (
    <main className="token-page" aria-busy="true" aria-label="Loading the token exit">
      <header className="token-header">
        <Skeleton width="90px" />
        <Skeleton className="sk-title" width="min(420px, 80%)" />
        <div className="flag-row"><Skeleton width="120px" /><Skeleton width="150px" /><Skeleton width="110px" /></div>
      </header>
      <section className="simulator">
        <div className="sim-numbers">{[0, 1, 2].map((key) => <div key={key}><Skeleton width="80px" /><Skeleton className="sk-number" width="70%" /></div>)}</div>
        <Skeleton className="sk-slider" />
        <Skeleton className="sk-chart" />
      </section>
      <p className="sr-only">Reading pools from CoinGecko and building the exit curve.</p>
    </main>
  );
}
