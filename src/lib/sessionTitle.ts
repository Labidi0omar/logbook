import type { WorkSession } from "../bindings/WorkSession";

/** Claude Code names most sessions itself. */
export function sessionTitle({ title, features, asked }: WorkSession): string {
  const request = asked[0]?.text.split("\n")[0] ?? "";
  const short = request.length > 70 ? `${request.slice(0, 70).trimEnd()}…` : request;
  return title || features[0]?.feature || short || "Session";
}
