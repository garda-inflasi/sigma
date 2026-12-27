import 'dart:io';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_image_compress/flutter_image_compress.dart';
import 'package:image_picker/image_picker.dart';
import 'package:path_provider/path_provider.dart';

import '../../../domain/models/evidence_photo.dart';

class PhotoService {
  const PhotoService();

  static const _longestSide = 1280;
  static const _largestSize = 900 * 1000;
  static const _qualities = [80, 70, 60, 50, 40];

  /// Null when the officer changed their mind. The system picker needs no storage permission.
  Future<String?> pick(PhotoOrigin origin) async {
    try {
      final file = await ImagePicker().pickImage(
        source: origin == PhotoOrigin.camera ? ImageSource.camera : ImageSource.gallery,
        requestFullMetadata: false,
      );
      return file?.path;
    } on PlatformException catch (error) {
      throw PhotoException(
        error.code == 'camera_access_denied' ? PhotoProblem.cameraDenied : PhotoProblem.unreadable,
      );
    }
  }

  /// Upright, at most 1280 px, under 900 KB and without EXIF. Runs in native code, off the UI isolate.
  Future<EvidencePhoto> compress(String path) async {
    final source = File(path);
    if (!isSupported(await _firstBytes(source))) throw const PhotoException(PhotoProblem.unsupportedFormat);
    final shortSide = await _shortSideAfterScaling(path);
    final folder = await getTemporaryDirectory();
    final target = '${folder.path}/evidence-${DateTime.now().microsecondsSinceEpoch}.jpg';
    for (final quality in _qualities) {
      final XFile? result;
      try {
        // The plugin scales until the shorter side fits, whichever way the photo is turned.
        result = await FlutterImageCompress.compressAndGetFile(
          path,
          target,
          minWidth: shortSide,
          minHeight: shortSide,
          quality: quality,
        );
      } on Exception {
        throw const PhotoException(PhotoProblem.unreadable);
      }
      if (result == null) throw const PhotoException(PhotoProblem.unreadable);
      final size = await result.length();
      if (size <= _largestSize || quality == _qualities.last) {
        final original = await source.length();
        await delete(path);
        return EvidencePhoto(path: target, sizeBytes: size, originalSizeBytes: original);
      }
    }
    throw const PhotoException(PhotoProblem.unreadable);
  }

  Future<void> delete(String path) async {
    try {
      await File(path).delete();
    } on FileSystemException {
      // Already gone, or not ours to delete; the system empties the folder itself.
    }
  }

  /// JPEG, PNG, WebP, and the HEIC of iPhones, judged by the content and not the name.
  static bool isSupported(Uint8List bytes) {
    bool has(int offset, String text) =>
        bytes.length >= offset + text.length &&
        String.fromCharCodes(bytes, offset, offset + text.length) == text;
    final isJpeg = bytes.length > 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF;
    final isHeic = has(4, 'ftyp') && ['heic', 'heix', 'mif1', 'msf1', 'hevc'].any((brand) => has(8, brand));
    return isJpeg || has(1, 'PNG') || (has(0, 'RIFF') && has(8, 'WEBP')) || isHeic;
  }

  static Future<Uint8List> _firstBytes(File file) async {
    final reader = await file.open();
    try {
      return await reader.read(12);
    } finally {
      await reader.close();
    }
  }

  static Future<int> _shortSideAfterScaling(String path) async {
    try {
      final buffer = await ui.ImmutableBuffer.fromFilePath(path);
      final image = await ui.ImageDescriptor.encoded(buffer);
      final (width, height) = (image.width, image.height);
      image.dispose();
      buffer.dispose();
      final scale = min(1, _longestSide / max(width, height));
      return max(1, (min(width, height) * scale).round());
    } on Exception {
      throw const PhotoException(PhotoProblem.unreadable);
    }
  }
}
