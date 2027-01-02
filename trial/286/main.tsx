import { createRoot } from 'react-dom/client';

import Layout from './Layout';
import type { Part } from './Layout';
import samples from './samples.json';
import './trial.css';

const query = new URLSearchParams(location.search);
document.documentElement.dataset.theme = query.get('theme') ?? 'light';
const one = samples[query.get('case') as keyof typeof samples];

createRoot(document.getElementById('app')!).render(
    <main className="mx-auto max-w-[800px] space-y-6 p-5">
        <p className="ml-auto w-fit max-w-[85%] rounded-3xl bg-chat-user px-4 py-2.5 text-body-lg">
            {one.asked}
        </p>
        <Layout part={one.tree as unknown as Part} />
    </main>,
);
