import { redirect } from "next/navigation";
import { API_URL } from "@/app/components/api";

export const metadata = { title: "API docs", description: "Cashout OpenAPI documentation.", openGraph: { title: "Cashout API docs", description: "Cashout OpenAPI documentation." }, twitter: { card: "summary_large_image", title: "Cashout API docs", description: "Cashout OpenAPI documentation." } };

export default function DocsPage() {
  redirect(`${API_URL}/docs`);
}
