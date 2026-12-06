import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { AccuracyView } from "@/app/components/product";
export const metadata: Metadata = { title: `${APP_NAME} accuracy`, description: "A public record of Cashout estimates compared with Jupiter quotes." };
export default function AccuracyPage() { return <AccuracyView />; }
