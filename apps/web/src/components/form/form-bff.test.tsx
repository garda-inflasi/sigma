import assert from "node:assert/strict";
import { test } from "node:test";
import { render } from "@testing-library/react";
import { FormBff } from "./form-bff";

test("form dikirim sebagai POST bila browser mengirimnya sebelum React siap, sehingga isian tidak masuk ke URL", () => {
  const { container } = render(
    <FormBff onKirim={() => {}}>
      <input name="sandi" type="password" />
    </FormBff>,
  );
  assert.equal(container.querySelector("form")?.method, "post");
});
