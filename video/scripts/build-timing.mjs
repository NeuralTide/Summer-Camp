import {readFileSync,writeFileSync} from 'node:fs';
const edit=JSON.parse(readFileSync('src/edit.json'));
writeFileSync('build-timing.mjs',`export const takes=${JSON.stringify(edit.shots)};\nexport const closeAt=${edit.closeAt};\n`);
