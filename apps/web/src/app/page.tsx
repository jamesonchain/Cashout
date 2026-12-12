import type { Metadata } from "next";
import { APP_NAME, APP_PITCH } from "@/brand";
import HomeClient from "./home-client";
import { loadDemo } from "./home/data";

export const revalidate = 300;
export const metadata: Metadata = { title: `${APP_NAME} | ${APP_PITCH}`, description: "See what your Solana bag may actually cash out for.", openGraph: { title: `${APP_NAME} | ${APP_PITCH}`, description: "See what your Solana bag may actually cash out for." }, twitter: { card: "summary_large_image", title: `${APP_NAME} | ${APP_PITCH}`, description: "See what your Solana bag may actually cash out for." } };

export default async function Home() {
  return <HomeClient pitch={APP_PITCH} demo={await loadDemo()} />;
}
