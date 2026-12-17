import { Skeleton } from "@/app/components/shared";

export function HeaderSkeleton() {
  return (
    <header className="token-header" aria-busy="true">
      <Skeleton width="90px" />
      <Skeleton className="sk-title" width="min(420px, 80%)" />
      <div className="flag-row"><Skeleton width="120px" /><Skeleton width="150px" /><Skeleton width="110px" /></div>
    </header>
  );
}

export function FlagsSkeleton() {
  return <div className="flag-row" aria-busy="true"><Skeleton width="120px" /><Skeleton width="150px" /><Skeleton width="110px" /></div>;
}

export function ExitSkeleton() {
  return (
    <section className="simulator" aria-busy="true" aria-label="Loading the exit curve">
      <div className="sim-numbers">{[0, 1, 2].map((key) => <div key={key}><Skeleton width="80px" /><Skeleton className="sk-number" width="70%" /></div>)}</div>
      <Skeleton className="sk-slider" />
      <Skeleton className="sk-chart" />
      <p className="sr-only">Reading pools from CoinGecko and building the exit curve.</p>
    </section>
  );
}

export function DetailsSkeleton() {
  return (
    <div className="token-grid" aria-busy="true" aria-label="Loading pools and holders">
      <section className="pools">{[0, 1, 2, 3].map((key) => <Skeleton key={key} width="100%" />)}</section>
      <section className="holders">{[0, 1].map((key) => <Skeleton key={key} width="100%" />)}</section>
    </div>
  );
}
