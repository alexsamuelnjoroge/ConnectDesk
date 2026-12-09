import { describe, expect, test } from "vitest";

import { safeNext } from "./url";

describe("safeNext", () => {
  test("keeps same-site paths", () => {
    expect(safeNext("/invitations/accept")).toBe("/invitations/accept");
  });

  test.each([null, "", "https://evil.example", "//evil.example", "/\\evil.example", "javascript:x"])(
    "falls back to / for %s",
    (next) => {
      expect(safeNext(next)).toBe("/");
    },
  );
});
