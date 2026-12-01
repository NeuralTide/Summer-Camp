// The video renders the web app's own components out of packages/ui. Those
// files would otherwise resolve React 18 from the repo root while Remotion runs
// React 19 from here, and two Reacts in one tree break every hook.
// Paths are taken from the working directory (always video/): the Remotion CLI
// compiles its config to CommonJS, where import.meta is not available.
import {resolve} from 'node:path';
const pkg = name => resolve('node_modules', name);
export const webpackOverride = config => ({
  ...config,
  resolve: {...config.resolve, alias: {...(config.resolve?.alias ?? {}), react: pkg('react'), 'react-dom': pkg('react-dom')}},
});
