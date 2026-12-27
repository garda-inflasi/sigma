enum PhotoOrigin { camera, gallery }

/// Compressed proof photo, waiting to be saved with its price.
class EvidencePhoto {
  const EvidencePhoto({required this.path, required this.sizeBytes, required this.originalSizeBytes});

  final String path;
  final int sizeBytes;
  final int originalSizeBytes;
}

enum PhotoProblem {
  /// The camera permission was refused; the gallery still works.
  cameraDenied,
  unsupportedFormat,
  unreadable,
}

class PhotoException implements Exception {
  const PhotoException(this.problem);

  final PhotoProblem problem;
}
