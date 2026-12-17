import { GuidePage, guide, guideMeta } from "../components/guide";

const page = guide("3d-printing");

export const meta = () => guideMeta(page);

export default function Page() {
  return <GuidePage guide={page} />;
}
