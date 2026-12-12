import type { Metadata } from "next";
import { AccuracyData, getApiOrNull } from "@/app/components/api";
import { ErrorState } from "@/app/components/shared";
import { AccuracyView } from "./accuracy-view";

// Rendered per request (the API fetch itself is cached for 60 seconds) so a build without the
// API never bakes in an error page.
export const dynamic = "force-dynamic";

export const metadata: Metadata = { title: "Accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses.", openGraph: { title: "Cashout accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses." }, twitter: { card: "summary_large_image", title: "Cashout accuracy", description: "Every Cashout estimate checked against a real Jupiter quote, published with the misses." } };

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
