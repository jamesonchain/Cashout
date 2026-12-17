import { Skeleton } from "@/app/components/shared";

export default function AccuracyLoading() {
  return (
    <main className="accuracy-page" aria-busy="true" aria-label="Loading the accuracy scoreboard">
      <header className="accuracy-header"><p className="eyebrow">Accuracy</p><h1>Can you trust the number?</h1></header>
      <div className="sim-numbers">{[0, 1, 2].map((key) => <div key={key}><Skeleton width="90px" /><Skeleton className="sk-number" width="70%" /></div>)}</div>
      <Skeleton className="sk-chart" />
      <p className="sr-only">Reading every estimate checked against a Jupiter quote.</p>
    </main>
  );
}
