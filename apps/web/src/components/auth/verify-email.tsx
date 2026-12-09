"use client";

import { useEffect, useRef } from "react";

import { problemOf } from "@/lib/api";
import { useVerifyEmail } from "@/lib/account";
import { useFragmentToken } from "@/lib/url";

import { Notice } from "./notice";

/** Redeems the link from the "confirm your email" message. */
export function VerifyEmail() {
  const token = useFragmentToken();
  const verify = useVerifyEmail();
  const { mutate } = verify;
  // Links work once: never send the token twice (React may run effects twice
  // in development).
  const sent = useRef(false);

  useEffect(() => {
    if (token && !sent.current) {
      sent.current = true;
      mutate(token);
    }
  }, [token, mutate]);

  if (token === null || problemOf(verify.error)?.code === "invalid_token") {
    return (
      <Notice title="This link has expired" action={{ href: "/", label: "Go to ConnectDesk" }}>
        It may have been used already. Log in to check whether your email is confirmed, or to
        send a new link.
      </Notice>
    );
  }
  if (verify.isError) {
    return (
      <Notice title="We couldn't confirm your email">
        {problemOf(verify.error)?.title ?? "Something went wrong."} Reload the page to try again.
      </Notice>
    );
  }
  if (verify.isSuccess) {
    return (
      <Notice title="Email confirmed" action={{ href: "/", label: "Continue to ConnectDesk" }}>
        Thanks. You can now invite your team.
      </Notice>
    );
  }
  return <Notice title="Confirming your email…" />;
}
