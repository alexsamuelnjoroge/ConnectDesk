"use client";

import { type FormEvent, useState } from "react";

import { Alert, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldGroup } from "@/components/ui/field";
import { fieldErrors, problemOf } from "@/lib/api";
import { useResetPassword } from "@/lib/account";
import { useHydrated } from "@/lib/use-hydrated";
import { useFragmentToken } from "@/lib/url";

import { FormField } from "./form-field";
import { Notice } from "./notice";

/** Chooses a new password from the link in the reset email. */
export function ResetPasswordForm() {
  const token = useFragmentToken();
  const reset = useResetPassword();
  const hydrated = useHydrated();
  const [mismatch, setMismatch] = useState(false);
  const problem = problemOf(reset.error);
  const errors = fieldErrors(problem);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!token) return;
    const form = new FormData(event.currentTarget);
    const password = String(form.get("new_password") ?? "");
    const confirm = String(form.get("confirm_password") ?? "");
    setMismatch(password !== confirm);
    if (password !== confirm) return;
    reset.mutate({ token, new_password: password });
  }

  if (token === null || problem?.code === "invalid_token") {
    return (
      <Notice
        title="This link has expired"
        action={{ href: "/forgot-password", label: "Send a new link" }}
      >
        Reset links work once, for 1 hour.
      </Notice>
    );
  }
  if (reset.isSuccess) {
    return (
      <Notice title="Password changed" action={{ href: "/login", label: "Log in" }}>
        For your security you&apos;ve been signed out everywhere. Log in with your new password.
      </Notice>
    );
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Choose a new password</CardTitle>
        <CardDescription>You&apos;ll be signed out on all your devices.</CardDescription>
      </CardHeader>
      <CardContent>
        <form method="post" onSubmit={onSubmit} noValidate>
          <FieldGroup>
            {problem && problem.code !== "validation_failed" && (
              <Alert variant="destructive">
                <AlertTitle>{problem.title}</AlertTitle>
              </Alert>
            )}
            <FormField
              name="new_password"
              label="New password"
              type="password"
              autoComplete="new-password"
              description="At least 12 characters. A short phrase is easy to remember."
              required
              error={errors.new_password}
            />
            <FormField
              name="confirm_password"
              label="Confirm new password"
              type="password"
              autoComplete="new-password"
              required
              error={mismatch ? "Passwords don't match" : undefined}
            />
            <Button type="submit" disabled={!hydrated || !token || reset.isPending}>
              {reset.isPending ? "Saving…" : "Change password"}
            </Button>
          </FieldGroup>
        </form>
      </CardContent>
    </Card>
  );
}
