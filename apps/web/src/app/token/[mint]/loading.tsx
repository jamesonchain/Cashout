import { ExitSkeleton, HeaderSkeleton } from "./skeletons";

export default function TokenLoading() {
  return (
    <main className="token-page" aria-busy="true" aria-label="Loading the token exit">
      <HeaderSkeleton />
      <ExitSkeleton />
    </main>
  );
}
