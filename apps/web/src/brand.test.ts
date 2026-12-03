import { describe, expect, it } from "vitest";
import { APP_NAME, APP_PITCH } from "./brand";
describe("brand", () => { it("has a single product identity", () => { expect(APP_NAME).toBe("Cashout"); expect(APP_PITCH).toContain("payslip"); }); });
