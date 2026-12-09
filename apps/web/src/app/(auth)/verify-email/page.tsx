import type { Metadata } from "next";

import { VerifyEmail } from "@/components/auth/verify-email";

export const metadata: Metadata = { title: "Confirm your email · ConnectDesk" };

export default function Page() {
  return <VerifyEmail />;
}
