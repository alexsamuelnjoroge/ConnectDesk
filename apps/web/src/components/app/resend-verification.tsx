"use client";

import { Button } from "@/components/ui/button";
import { problemOf } from "@/lib/api";
import { useResendVerification } from "@/lib/account";

/** "Send the link again", with the outcome in words. */
export function ResendVerification() {
  const resend = useResendVerification();
  const problem = problemOf(resend.error);

  if (resend.isSuccess) {
    return <p className="text-sm">Sent. Check your inbox (and spam folder).</p>;
  }
  return (
    <div className="flex flex-wrap items-center gap-3">
      <Button
        size="sm"
        variant="outline"
        disabled={resend.isPending}
        onClick={() => resend.mutate()}
      >
        {resend.isPending ? "Sending…" : "Send the link again"}
      </Button>
      {problem && (
        <span role="alert" className="text-sm text-destructive">
          {problem.code === "rate_limited"
            ? "We just sent one. Wait a minute before asking again."
            : problem.title}
        </span>
      )}
    </div>
  );
}
