import type { Metadata } from "next";
import { AccuracyData, BreakdownData, getApiOrNull } from "@/app/components/api";
import { ErrorState } from "@/app/components/shared";
import { AccuracyView } from "./accuracy-view";

// Rendered per request (the API fetch itself is cached for 60 seconds) so a build without the
// API never bakes in an error page.
export const dynamic = "force-dynamic";

/** The model version the calibration worker runs now. */
const CURRENT_MODEL = "v4-onchain-pools";
const ACCURACY_TIMEOUT_MS = 25_000;

export const metadata: Metadata = { title: "Accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses.", openGraph: { title: "Cashout accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses." }, twitter: { card: "summary_large_image", title: "Cashout accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses." } };

export default async function AccuracyPage() {
  const [data, current, exitPairs] = await Promise.all([
    // The full sample list is large and grows with every run; a short timeout made the cached
    // copy's background refresh fail, so the page kept serving an old scoreboard.
    getApiOrNull<AccuracyData>("/v1/accuracy", 60, ACCURACY_TIMEOUT_MS),
    getApiOrNull<BreakdownData>(`/v1/accuracy/breakdown?model=${CURRENT_MODEL}`, 60),
    getApiOrNull<BreakdownData>("/v1/accuracy/breakdown?model=v2-exit-pairs", 60),
  ]);
  if (!data) {
    return (
      <main className="accuracy-page">
        <header className="accuracy-header"><p className="eyebrow">Accuracy</p><h1>Can you trust the number?</h1></header>
        <ErrorState title="The scoreboard could not load." message="The accuracy service did not answer. We show nothing rather than an old or made up score." />
      </main>
    );
  }
  return <AccuracyView data={data} current={current} steps={{ exitPairs: exitPairs?.model_comparison ?? null, onchain: current?.model_comparison ?? null }} />;
}
