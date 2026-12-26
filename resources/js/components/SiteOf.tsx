import type { ExtraProps } from 'react-markdown';

import { otherSite, wordsIn } from '@/lib/markdown';

interface Props {
    href: string;
    link: ExtraProps['node'];
}

/** The site behind a link, only where its words name another one. It's ours to say, so nobody can select it in a quote. */
export default function SiteOf({ href, link }: Props) {
    const site = otherSite(wordsIn(link), href);

    return site && <span className="text-label text-muted-foreground select-none"> ({site})</span>;
}
