import Link from "next/link";
import type { ReactNode } from "react";

import { buttonVariants } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";

interface NoticeProps {
  title: string;
  children?: ReactNode;
  /** A primary link shown as a button. */
  action?: { href: string; label: string };
}

/** A short message card for the outcome of an emailed link or a form. */
export function Notice({ title, children, action }: NoticeProps) {
  return (
    <Card>
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        {children && <CardDescription>{children}</CardDescription>}
      </CardHeader>
      {action && (
        <CardContent>
          <Link href={action.href} className={buttonVariants({ className: "w-full" })}>
            {action.label}
          </Link>
        </CardContent>
      )}
    </Card>
  );
}
