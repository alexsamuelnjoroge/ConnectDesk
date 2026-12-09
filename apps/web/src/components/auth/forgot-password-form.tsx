"use client";

import Link from "next/link";
import type { FormEvent } from "react";

import { Alert, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldGroup } from "@/components/ui/field";
import { fieldErrors, problemOf } from "@/lib/api";
import { useRequestPasswordReset } from "@/lib/account";
import { useHydrated } from "@/lib/use-hydrated";

import { FormField } from "./form-field";
import { Notice } from "./notice";

export function ForgotPasswordForm() {
  const request = useRequestPasswordReset();
  const hydrated = useHydrated();
  const problem = problemOf(request.error);
  const errors = fieldErrors(problem);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    request.mutate(String(form.get("email") ?? ""));
  }

  if (request.isSuccess) {
    // Same answer whether or not the email has an account.
    return (
      <Notice title="Check your email" action={{ href: "/login", label: "Back to log in" }}>
        If {request.variables} has a ConnectDesk account, we&apos;ve sent a link to reset the
        password. It works for 1 hour.
      </Notice>
    );
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Reset your password</CardTitle>
        <CardDescription>We&apos;ll email you a link to choose a new one.</CardDescription>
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
              name="email"
              label="Email"
              type="email"
              autoComplete="email"
              required
              error={errors.email}
            />
            <Button type="submit" disabled={!hydrated || request.isPending}>
              {request.isPending ? "Sending…" : "Send reset link"}
            </Button>
            <p className="text-center text-sm text-muted-foreground">
              Remembered it?{" "}
              <Link href="/login" className="underline underline-offset-4">
                Log in
              </Link>
            </p>
          </FieldGroup>
        </form>
      </CardContent>
    </Card>
  );
}
