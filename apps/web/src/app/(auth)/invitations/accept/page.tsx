import type { Metadata } from "next";

import { AcceptInvitation } from "@/components/auth/accept-invitation";

export const metadata: Metadata = { title: "Join a workspace · ConnectDesk" };

export default function Page() {
  return <AcceptInvitation />;
}
