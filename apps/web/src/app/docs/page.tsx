import { redirect } from "next/navigation";
import { API_URL } from "@/app/components/api";

export const metadata = { title: "API docs", description: "Cashout OpenAPI documentation." };

export default function DocsPage() {
  redirect(`${API_URL}/docs`);
}
