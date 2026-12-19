ObjC.import('Foundation'); ObjC.import('Vision'); ObjC.import('AppKit');
function run(argv) {
  return JSON.stringify(argv.map(path => {
    const handler = $.VNImageRequestHandler.alloc.initWithURLOptions($.NSURL.fileURLWithPath(path), $());
    const request = $.VNDetectBarcodesRequest.alloc.init;
    const error = Ref();
    handler.performRequestsError($.NSArray.arrayWithObject(request), error);
    const out = [];
    const results = request.results;
    for (let i = 0; i < results.count; i++) { const o = results.objectAtIndex(i); out.push([ObjC.unwrap(o.symbology), ObjC.unwrap(o.payloadStringValue)]); }
    return out;
  }));
}
