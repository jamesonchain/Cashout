import type { Metadata } from "next";
import { AccuracyData, getApiOrNull } from "@/app/components/api";
import { ErrorState } from "@/app/components/shared";
import { AccuracyView } from "./accuracy-view";

export const metadata: Metadata = { title: "Accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses." };

export default async function AccuracyPage() {
  const data = await getApiOrNull<AccuracyData>("/v1/accuracy", 60);
  if (!data) {
    return (
      <main className="accuracy-page">
        <header className="accuracy-header"><p className="eyebrow">Accuracy</p><h1>Can you trust the number?</h1></header>
        <ErrorState title="The scoreboard could not load." message="The accuracy service did not answer. We show nothing rather than an old or made up score." />
      </main>
    );
  }
  return <AccuracyView data={data} />;
}
