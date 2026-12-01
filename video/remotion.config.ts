import {Config} from '@remotion/cli/config';
// @ts-expect-error plain ESM helper shared with the node scripts
import {webpackOverride} from './webpack-override.mjs';
Config.overrideWebpackConfig(webpackOverride);
Config.setVideoImageFormat('jpeg');
Config.setJpegQuality(95);
