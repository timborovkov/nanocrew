import type { Connection, PictureModel } from '@/lib/types';

/** What a picture costs, for the models whose maker asks a fixed price for one. */
const COSTS: Record<string, string> = {
    'gemini-nano-banana-3': 'about 3 cents',
    'gemini-nano-banana-2.1': 'about 3 cents',
    'grok-imagine-image-2.0': '4 to 9 cents',
    'grok-imagine-image': 'about 2 cents',
};

/** The server has the same list, in `services/image_models.rs`. */
export function canMakePictures({ provider }: Pick<Connection, 'provider'>): boolean {
    return provider !== 'anthropic';
}

/** Why a ChatGPT plan can't make pictures yet, and what to do about it. */
export function planNeeds(need: PictureModel['need']): string | undefined {
    switch (need) {
        case 'sign_in':
            return 'One step left: Codex makes the pictures on a ChatGPT plan, and it has a sign-in of its own.';
        case 'internet':
            return 'Codex makes the pictures on a ChatGPT plan, but computers have no internet access here. Whoever runs this server can turn it on.';
        default:
            return undefined;
    }
}

/** Who gets what a nano wants drawn, and who pays, in words for people who don't know the companies. */
export function wherePicturesGo(
    { provider, label }: Pick<Connection, 'provider' | 'label'>,
    model: string,
): string {
    const sent = 'What to draw, and a picture your nano changes, goes to';

    if (provider === 'compatible') {
        return `${sent} ${label}. Nanocrew doesn’t know what that costs, so it doesn’t count towards your spending limit.`;
    }

    if (provider === 'chat_gpt') {
        return `${sent} OpenAI, through Codex on your coding computer. It uses the Codex limits of your plan faster than text does, and the free plan has no pictures. One request gets 10 at most.`;
    }

    const cost = COSTS[model];
    const price = cost
        ? `A picture costs ${cost} on your account.`
        : `You pay for each picture on your account, and ${label} lists what it costs.`;
    const counted = `${price} It counts towards your spending limit, and one request gets 10 at most.`;

    switch (provider) {
        case 'open_router':
            return `${sent} OpenRouter, which passes it on to a company that runs the model. Only ones that don’t train on it are asked. ${counted}`;
        default:
            return `${sent} ${label}. ${counted}`;
    }
}
