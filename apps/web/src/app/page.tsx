import { APP_NAME, APP_PITCH } from "@/brand";
import HomeClient from "./home-client";

export default function Home() {
  return <HomeClient appName={APP_NAME} pitch={APP_PITCH} demoWallet={process.env.DEMO_WALLET ?? ""} />;
}
