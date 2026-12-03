import { install } from "../model/install";

export function InstallForm({ label }: { label: string }) {
  return (
    <form action={install}>
      <button className="button primary" type="submit">
        {label}
      </button>
    </form>
  );
}
