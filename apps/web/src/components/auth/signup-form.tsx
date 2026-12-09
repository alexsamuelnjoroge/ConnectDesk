"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import type { FormEvent } from "react";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { FieldGroup } from "@/components/ui/field";
import { ApiProblemError, fieldErrors } from "@/lib/api";
import { useSignup } from "@/lib/session";
import { useHydrated } from "@/lib/use-hydrated";

import { FormField } from "./form-field";

export function SignupForm() {
  const router = useRouter();
  const signup = useSignup();
  const hydrated = useHydrated();
  const problem = signup.error instanceof ApiProblemError ? signup.error.problem : null;
  const errors = fieldErrors(problem);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    signup.mutate(
      {
        display_name: String(form.get("display_name") ?? ""),
        email: String(form.get("email") ?? ""),
        password: String(form.get("password") ?? ""),
        workspace_name: String(form.get("workspace_name") ?? ""),
      },
      { onSuccess: () => router.replace("/") },
    );
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Create your workspace</CardTitle>
        <CardDescription>
          Set up ConnectDesk for your business. You can invite your team next.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {/* method=post: a submit before hydration must never put the password in the URL. */}
        <form method="post" onSubmit={onSubmit} noValidate>
          <FieldGroup>
            {problem && problem.code !== "validation_failed" && (
              <Alert variant="destructive">
                <AlertTitle>{problem.title}</AlertTitle>
                {problem.detail && <AlertDescription>{problem.detail}</AlertDescription>}
              </Alert>
            )}
            <FormField
              name="display_name"
              label="Your name"
              autoComplete="name"
              required
              error={errors.display_name}
            />
            <FormField
              name="email"
              label="Work email"
              type="email"
              autoComplete="email"
              required
              error={errors.email}
            />
            <FormField
              name="password"
              label="Password"
              type="password"
              autoComplete="new-password"
              description="At least 12 characters. A short phrase works well."
              required
              error={errors.password}
            />
            <FormField
              name="workspace_name"
              label="Business name"
              autoComplete="organization"
              required
              error={errors.workspace_name}
            />
            <Button type="submit" disabled={!hydrated || signup.isPending}>
              {signup.isPending ? "Creating workspace…" : "Create workspace"}
            </Button>
            <p className="text-center text-sm text-muted-foreground">
              Already have an account?{" "}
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
