import { ArticlePage, article, articleMeta } from "../components/article";

const page = article("ai-cad-benchmark");

export const meta = () => articleMeta(page);

export default function Page() {
  return <ArticlePage article={page} />;
}
