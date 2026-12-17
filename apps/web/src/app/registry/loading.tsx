import { Skeleton } from "@/app/components/shared";

export default function RegistryLoading() {
  return (
    <main className="registry-page" aria-busy="true" aria-label="Loading the depth registry">
      <header className="registry-header"><p className="eyebrow">Depth registry</p><Skeleton className="sk-title" width="min(460px, 80%)" /><Skeleton width="min(620px, 90%)" /></header>
      <div className="registry-skeleton">{Array.from({ length: 8 }, (_, key) => <Skeleton key={key} width="100%" />)}</div>
      <p className="sr-only">Reading the devnet registry accounts.</p>
    </main>
  );
}
