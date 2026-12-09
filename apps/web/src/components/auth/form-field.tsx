import { type ComponentProps, useId } from "react";

import { Field, FieldDescription, FieldError, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";

interface FormFieldProps extends ComponentProps<typeof Input> {
  name: string;
  label: string;
  description?: string;
  error?: string;
}

/** A labelled input with an optional hint and server-side error message. */
export function FormField({ name, label, description, error, ...input }: FormFieldProps) {
  // Unique per instance: Next.js keeps recently visited pages mounted (hidden),
  // so a name-based id would collide across the login, sign-up and reset pages.
  const id = `${useId()}-${name}`;
  const describedBy = [description && `${id}-description`, error && `${id}-error`]
    .filter(Boolean)
    .join(" ");
  return (
    <Field data-invalid={error ? true : undefined}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Input
        id={id}
        name={name}
        aria-invalid={error ? true : undefined}
        aria-describedby={describedBy || undefined}
        {...input}
      />
      {description && !error && (
        <FieldDescription id={`${id}-description`}>{description}</FieldDescription>
      )}
      {error && <FieldError id={`${id}-error`}>{error}</FieldError>}
    </Field>
  );
}
