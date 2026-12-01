// Grades the demo lesson's cited paragraph with the app's own provenance code
// (packages/core/dist/archive.js) against the archived Wikipedia text, and
// stores the result the video's source viewer shows. Run after editing either.
import {readFileSync, writeFileSync} from 'node:fs';
import {gradeSupport, locateQuote} from '../../packages/core/dist/archive.js';
const path = 'demo-data/sources/fraunhofer-lines.json';
const source = JSON.parse(readFileSync(path, 'utf8'));
// The archive keeps page text, not wiki markup: section headings become plain lines.
source.text = source.text.replace(/\n*== (.+?) ==\n*/g, '\n\n$1\n');
const course = JSON.parse(readFileSync('demo-data/courses/astronomy.json', 'utf8'));
const notes = course.units[0].lessons[0].notes;
const block = notes.split('\n').find(line => line.startsWith('Dark lines in a star'));
const quote = 'They inferred that dark lines in the solar spectrum are caused by absorption by chemical elements in the solar atmosphere.';
const claim = {text: 'Dark lines in a star’s spectrum are caused by absorption by chemical elements in its atmosphere.', quote};
const at = locateQuote(source.text, quote);
if (!at || at.kind !== 'verbatim') throw new Error('Quote is not verbatim in the archived text');
const grade = gradeSupport(block, claim);
source.citation = {block, claim: claim.text, quote, start: at.start, end: at.end, support: grade.level, score: grade.score, verified: true};
writeFileSync(path, JSON.stringify(source, null, 1) + '\n');
console.log(source.citation);
