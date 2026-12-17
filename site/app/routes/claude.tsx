import { GuidePage, guide, guideMeta } from "../components/guide";

const page = guide("claude");

export const meta = () => guideMeta(page);

export default function Page() {
  return <GuidePage guide={page} />;
}
