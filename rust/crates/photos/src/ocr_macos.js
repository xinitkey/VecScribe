// Text recognition of macOS, run by osascript: prints [[text, left, top, width, height], ...]
// in fractions of the picture.
ObjC.import("Foundation");
ObjC.import("Vision");

function run(argv) {
  const request = $.VNRecognizeTextRequest.alloc.init;
  request.recognitionLevel = 0;
  request.usesLanguageCorrection = true;
  request.recognitionLanguages = $(["ru-RU", "en-US"]);
  const picture = $.VNImageRequestHandler.alloc.initWithURLOptions($.NSURL.fileURLWithPath(argv[0]), $({}));
  const error = Ref();
  if (!picture.performRequestsError($([request]), error)) throw new Error(ObjC.unwrap(error[0].localizedDescription));
  const lines = [];
  for (let i = 0; i < request.results.count; i++) {
    const found = request.results.objectAtIndex(i), box = found.boundingBox;
    const best = found.topCandidates(1).objectAtIndex(0);
    lines.push([ObjC.unwrap(best.string), box.origin.x, 1 - box.origin.y - box.size.height, box.size.width, box.size.height]);
  }
  return JSON.stringify(lines);
}
