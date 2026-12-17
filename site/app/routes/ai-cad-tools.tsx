import { ArticlePage, article, articleMeta } from "../components/article";

const page = article("ai-cad-tools");

export const meta = () => articleMeta(page);

export default function Page() {
  return <ArticlePage article={page} />;
}
