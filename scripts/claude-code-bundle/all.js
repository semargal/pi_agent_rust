// Only the Anthropic models: the real module brings every provider.
import { ANTHROPIC_MODELS } from "./pi-ai/dist/providers/anthropic.models.js";
export const getBuiltinModels = () => Object.values(ANTHROPIC_MODELS);
