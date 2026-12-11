import { APP_PITCH } from "@/brand";
import HomeClient from "./home-client";
import { loadDemo } from "./home/data";

export const revalidate = 300;

export default async function Home() {
  return <HomeClient pitch={APP_PITCH} demo={await loadDemo()} />;
}
