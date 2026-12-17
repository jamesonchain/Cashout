import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  reactStrictMode: true,
  experimental: {
    // Keep visited dynamic pages (token, wallet, accuracy, registry) in the browser's router cache
    // for 60 seconds, matching the 60 second data cache. A repeat visit then renders from memory
    // instead of a round trip to the server function. The default for dynamic pages is 0.
    staleTimes: { dynamic: 60 },
  },
};

export default nextConfig;
