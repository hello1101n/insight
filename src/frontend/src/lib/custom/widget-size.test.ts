import { describe, expect, it } from "vitest";

import type { Dashboard } from "@/api/custom-client";
import { resized, sizedWidgets } from "@/lib/custom/widget-size";

describe("sizedWidgets", () => {
  it.each([
    [
      "an item list",
      {
        items: [
          { heading: "Throughput" },
          { widget: "w1" },
          { widget: "w2", size: "small" },
        ],
      },
      [
        { place: 1, widget: "w1", size: "medium" },
        { place: 2, widget: "w2", size: "small" },
      ],
    ],
    [
      "the older shorthand",
      { widgets: ["w1", "w2"] },
      [
        { place: 0, widget: "w1", size: "medium" },
        { place: 1, widget: "w2", size: "medium" },
      ],
    ],
    [
      "a size that is not a class, shown as the default",
      { items: [{ widget: "w1", size: "huge" }] },
      [{ place: 0, widget: "w1", size: "medium" }],
    ],
    ["items that are not a list", { items: 3, widgets: ["w1"] }, []],
    [
      "an item that is not a widget",
      { items: [null, 7, { widget: 7 }, { widget: "w1" }] },
      [{ place: 3, widget: "w1", size: "medium" }],
    ],
    ["nothing", {}, []],
  ])("lists the widgets of %s by place", (_case, document, expected) => {
    expect(sizedWidgets(document)).toEqual(expected);
  });
});

describe("resized", () => {
  it("changes only the chosen item's size and keeps every other field of the body", () => {
    const body = {
      title: "Delivery",
      items: [
        { heading: "Throughput" },
        { widget: "w1", size: "small" },
        { widget: "w1" },
        { text: "Bots excluded." },
      ],
      time_ranges: ["P7D", "P30D"],
      default_range: "P30D",
      later_field: { kept: true },
    } as Dashboard;

    expect(resized(body, 2, "large")).toEqual({
      title: "Delivery",
      items: [
        { heading: "Throughput" },
        { widget: "w1", size: "small" },
        { widget: "w1", size: "large" },
        { text: "Bots excluded." },
      ],
      time_ranges: ["P7D", "P30D"],
      default_range: "P30D",
      later_field: { kept: true },
    });
  });

  it("writes the older widget shorthand out as items, so the size has a place", () => {
    expect(
      resized({ title: "Delivery", widgets: ["w1", "w2"] }, 1, "small")
    ).toEqual({
      title: "Delivery",
      items: [{ widget: "w1" }, { widget: "w2", size: "small" }],
    });
  });

  it("leaves a heading, a text or a place past the end as it is", () => {
    const body: Dashboard = {
      title: "Delivery",
      items: [{ heading: "Throughput" }, { text: "Bots excluded." }],
    };

    expect(resized(body, 0, "large")).toEqual(body);
    expect(resized(body, 1, "large")).toEqual(body);
    expect(resized(body, 5, "large")).toEqual(body);
  });

  it("does not change the body it was given", () => {
    const body: Dashboard = { title: "Delivery", items: [{ widget: "w1" }] };

    resized(body, 0, "small");

    expect(body).toEqual({ title: "Delivery", items: [{ widget: "w1" }] });
  });
});
