import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";

import Home from "./page";

afterEach(cleanup);

test("home page shows the product name", () => {
  render(<Home />);
  expect(
    screen.getByRole("heading", { level: 1, name: "ConnectDesk" }),
  ).toBeDefined();
});
