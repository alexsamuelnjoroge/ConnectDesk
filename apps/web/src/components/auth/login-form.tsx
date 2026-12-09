"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import type { FormEvent } from "react";

import { Alert, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldGroup } from "@/components/ui/field";
import { ApiProblemError, fieldErrors } from "@/lib/api";
import { useLogin } from "@/lib/session";
import { useHydrated } from "@/lib/use-hydrated";

import { FormField } from "./form-field";

export function LoginForm() {
  const router = useRouter();
  const login = useLogin();
  const hydrated = useHydrated();
  const problem = login.error instanceof ApiProblemError ? login.error.problem : null;
  const errors = fieldErrors(problem);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    login.mutate(
      {
        email: String(form.get("email") ?? ""),
        password: String(form.get("password") ?? ""),
      },
      { onSuccess: () => router.replace("/") },
    );
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Log in</CardTitle>
        <CardDescription>Welcome back to ConnectDesk.</CardDescription>
      </CardHeader>
      <CardContent>
        {/* method=post: a submit before hydration must never put the password in the URL. */}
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
            <FormField
              name="password"
              label="Password"
              type="password"
              autoComplete="current-password"
              required
              error={errors.password}
            />
            <Button type="submit" disabled={!hydrated || login.isPending}>
              {login.isPending ? "Logging in…" : "Log in"}
            </Button>
            <p className="text-center text-sm text-muted-foreground">
              New to ConnectDesk?{" "}
              <Link href="/signup" className="underline underline-offset-4">
                Create a workspace
              </Link>
            </p>
          </FieldGroup>
        </form>
      </CardContent>
    </Card>
  );
}
