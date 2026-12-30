export type SearchService =
    'built_in' | 'off' | 'searxng' | 'keenable' | 'firecrawl' | 'treg' | 'monid';

interface Service {
    id: SearchService;
    label: string;
    /** What someone should know before they choose it. */
    about: string;
    /** What it needs besides a yes. */
    wants?: 'address' | 'key';
    /** Whether it also works without what it wants. */
    optional?: boolean;
}

export const SERVICES: [Service, ...Service[]] = [
    {
        id: 'built_in',
        label: 'Built-in search (free)',
        about: 'Runs on this server and keeps nothing. It passes searches on to Google, and to DuckDuckGo when Google finds nothing or doesn’t answer. They get the words and this server’s address, but not who asks. Both can refuse a server that searches a lot, sooner at a cloud provider. Then nanos hear that the search failed, and nothing else takes over. If that happens often, choose another service.',
    },
    {
        id: 'off',
        label: 'Off',
        about: 'Nanos can’t search the web, so no words go anywhere. They can still read a page when they have its address. To stop that too, block it in Approvals.',
    },
    {
        id: 'searxng',
        label: 'Your own SearXNG',
        about: 'You run it yourself, and it passes searches on to search engines without saying who asks. They still get the words and the address SearXNG runs at. If it fails, nanos hear that the search failed. Nothing else takes over.',
        wants: 'address',
    },
    {
        id: 'keenable',
        label: 'Keenable (free)',
        about: 'Works without a key or an account. Keenable gets the words of every search and this server’s address. It keeps them for as long as it likes and may use them to improve its service. If you don’t want that, choose something else.',
    },
    {
        id: 'firecrawl',
        label: 'Firecrawl',
        about: 'Gets the words of every search, and the address of a page that only lets browsers in or needs scripts, because it can read those. With a key from firecrawl.dev you pay for each one. Without a key it’s free, up to a limit a day that Firecrawl doesn’t name.',
        wants: 'key',
        optional: true,
    },
    {
        id: 'treg',
        label: 'Treg',
        about: 'You pay Treg for each search, usually around a tenth of a cent, and Nanocrew allows one cent at most. It hands the words of every search on to one of many services, and also the address of a page that only lets browsers in or needs scripts. Nanos can’t use anything else Treg offers this way.',
        wants: 'key',
    },
    {
        id: 'monid',
        label: 'Monid',
        about: 'You pay Monid for each search, usually a tenth of a cent, and Nanocrew allows one cent at most. It hands the words of every search on to Parallel, and also the address of a page that only lets browsers in or needs scripts. Monid keeps both, and what comes back, until you ask it to delete them. Nanos can’t use anything else Monid offers this way.',
        wants: 'key',
    },
];
