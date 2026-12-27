import { ArticlePage, article, articleMeta } from "../components/article";

const page = article("claude-3d-builds-alternative");

export const meta = () => articleMeta(page);

export default function Page() {
  return <ArticlePage article={page} />;
}
