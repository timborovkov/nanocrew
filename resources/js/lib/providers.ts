import type { Provider } from '@/lib/types';

interface Details {
    name: string;
    /** What it takes to use it, or what it's good for. */
    about: string;
    /** Where people get a key. */
    keyPage: string | null;
    placeholder: string;
}

export const PROVIDERS: Record<Provider, Details> = {
    anthropic: {
        name: 'Anthropic',
        about: 'Claude models, with an API key.',
        keyPage: 'platform.claude.com/settings/keys',
        placeholder: 'sk-ant-…',
    },
    open_ai: {
        name: 'OpenAI',
        about: 'GPT models, with an API key.',
        keyPage: 'platform.openai.com/api-keys',
        placeholder: 'sk-…',
    },
    // Connected by signing in, so it has no key...
    chat_gpt: {
        name: 'ChatGPT plan',
        about: 'Uses your Go, Plus, Pro or Business plan. You don’t need a key.',
        keyPage: null,
        placeholder: '',
    },
    open_router: {
        name: 'OpenRouter',
        about: 'Models from many companies, with one API key.',
        keyPage: 'openrouter.ai/settings/keys',
        placeholder: 'sk-or-…',
    },
    gemini: {
        name: 'Google Gemini',
        about: 'Gemini models, with an API key.',
        keyPage: 'aistudio.google.com/apikey',
        placeholder: 'AIza…',
    },
    xai: {
        name: 'xAI',
        about: 'Grok models, with an API key.',
        keyPage: 'console.x.ai',
        placeholder: 'xai-…',
    },
    compatible: {
        name: 'Ollama or another server',
        about: 'Runs on your own computer, or anywhere that works like OpenAI’s.',
        keyPage: null,
        placeholder: '',
    },
};

/** Where people see what they've used, and limit what each app may. */
export const CHATGPT_USAGE = 'https://chatgpt.com/settings/usage';

/** How the credits that come with a Claude plan pay for a key. Nobody can sign in with the plan itself. */
export const CLAUDE_CREDITS_GUIDE =
    'https://github.com/timborovkov/nanocrew/blob/main/docs/models.md#a-claude-plan';

export const PROVIDER_IDS = Object.keys(PROVIDERS) as Provider[];
