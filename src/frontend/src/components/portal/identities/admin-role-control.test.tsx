// @vitest-environment jsdom
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import { IdentityApiError } from "@/api/identity-client";

const hooks = vi.hoisted(() => {
  const verb = () => ({
    mutate: vi.fn(),
    isPending: false,
    isError: false,
    error: null as unknown,
  });
  return {
    me: { isAdmin: true, isPending: false, isError: false, retry: vi.fn() },
    adminRole: {
      isAdmin: false,
      personRoleId: null as string | null,
      isPending: false,
      isUnknown: false,
    },
    grantAdmin: verb(),
    revokeAdmin: verb(),
  };
});
vi.mock("@/queries/identity-me", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/queries/identity-me")>()),
  useIsAdmin: () => hooks.me,
}));
vi.mock("@/queries/person-roles", () => ({
  usePersonAdminRole: () => hooks.adminRole,
  useGrantAdmin: () => hooks.grantAdmin,
  useRevokeAdmin: () => hooks.revokeAdmin,
}));

import { AdminRoleControl } from "./admin-role-control";

const ANN = "01900000-0000-7000-8000-0000000000a0";

function open() {
  return render(<AdminRoleControl personId={ANN} name="Ann Lee" />);
}

beforeEach(() => {
  hooks.me.isAdmin = true;
  hooks.me.isPending = false;
  hooks.me.isError = false;
  hooks.me.retry.mockReset();
  hooks.adminRole.isAdmin = false;
  hooks.adminRole.personRoleId = null;
  hooks.adminRole.isPending = false;
  hooks.adminRole.isUnknown = false;
  for (const verb of [hooks.grantAdmin, hooks.revokeAdmin]) {
    verb.mutate.mockReset();
    verb.isPending = false;
    verb.isError = false;
    verb.error = null;
  }
});

describe("the admin role control", () => {
  it("marks a subject who holds the admin role", () => {
    hooks.adminRole.isAdmin = true;
    hooks.adminRole.personRoleId = "pr-1";

    open();

    expect(screen.getByText("Admin")).toBeInTheDocument();
  });

  it("offers the grant to a subject who does not hold it", async () => {
    open();

    await userEvent.click(screen.getByRole("button", { name: "Make admin" }));

    expect(hooks.grantAdmin.mutate).toHaveBeenCalledTimes(1);
  });

  it("asks before it removes the admin role, and revokes by the assignment's own id", async () => {
    hooks.adminRole.isAdmin = true;
    hooks.adminRole.personRoleId = "pr-1";
    open();

    await userEvent.click(screen.getByRole("button", { name: "Remove admin" }));
    const confirm = within(screen.getByRole("alertdialog", { name: "Remove the admin role from Ann Lee?" }));
    expect(hooks.revokeAdmin.mutate).not.toHaveBeenCalled();
    await userEvent.click(confirm.getByRole("button", { name: "Remove admin" }));

    expect(hooks.revokeAdmin.mutate).toHaveBeenCalledWith("pr-1", expect.anything());
  });

  it("keeps the admin role when the admin cancels the removal", async () => {
    hooks.adminRole.isAdmin = true;
    hooks.adminRole.personRoleId = "pr-1";
    open();

    await userEvent.click(screen.getByRole("button", { name: "Remove admin" }));
    await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(hooks.revokeAdmin.mutate).not.toHaveBeenCalled();
  });

  it("offers nothing to a viewer who is not an admin", () => {
    hooks.me.isAdmin = false;

    open();

    expect(screen.queryByRole("button", { name: "Make admin" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Remove admin" })).not.toBeInTheDocument();
  });

  it("says the roles were not read rather than offering a verb against them", () => {
    hooks.adminRole.isUnknown = true;

    open();

    expect(screen.getByText("Admin status could not be read.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Make admin" })).not.toBeInTheDocument();
  });

  it("names the last-admin refusal instead of a generic failure", () => {
    hooks.adminRole.isAdmin = true;
    hooks.adminRole.personRoleId = "pr-1";
    hooks.revokeAdmin.isError = true;
    hooks.revokeAdmin.error = {
      status: 409,
      body: { context: { reason: "last_admin_protected" } },
    };

    open();

    expect(screen.getByText("The tenant's last admin cannot be removed.")).toBeInTheDocument();
  });

  it("offers a retry when the viewer's own role could not be checked", async () => {
    hooks.me.isAdmin = false;
    hooks.me.isError = true;

    open();

    await userEvent.click(
      screen.getByRole("button", { name: "Your admin status could not be checked. Retry." }),
    );
    expect(hooks.me.retry).toHaveBeenCalledTimes(1);
  });

  it("stays silent for a viewer confirmed not to be an admin", () => {
    hooks.me.isAdmin = false;

    open();

    expect(
      screen.queryByRole("button", { name: "Your admin status could not be checked. Retry." }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Make admin" })).not.toBeInTheDocument();
  });

  it("shows the service's reason when a grant fails for some other cause", () => {
    hooks.grantAdmin.isError = true;
    hooks.grantAdmin.error = new IdentityApiError(403, {
      context: { reason: "admin role required for this operation" },
    });

    open();

    expect(screen.getByText("admin role required for this operation")).toBeInTheDocument();
  });

  it("falls back to its own wording when the failure carries no reason", () => {
    hooks.grantAdmin.isError = true;
    hooks.grantAdmin.error = new IdentityApiError(500, null);

    open();

    expect(screen.getByText("The role was not changed. Try again.")).toBeInTheDocument();
  });
});
