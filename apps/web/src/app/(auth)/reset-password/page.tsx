import type { Metadata } from "next";

import { ResetPasswordForm } from "@/components/auth/reset-password-form";

export const metadata: Metadata = { title: "Choose a new password · ConnectDesk" };

export default function Page() {
  return <ResetPasswordForm />;
}
