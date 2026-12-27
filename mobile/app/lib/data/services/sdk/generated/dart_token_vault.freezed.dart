// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'dart_token_vault.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$VaultAnswer {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultAnswer);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'VaultAnswer()';
}


}

/// @nodoc
class $VaultAnswerCopyWith<$Res>  {
$VaultAnswerCopyWith(VaultAnswer _, $Res Function(VaultAnswer) __);
}


/// Adds pattern-matching-related methods to [VaultAnswer].
extension VaultAnswerPatterns on VaultAnswer {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( VaultAnswer_Done value)?  done,TResult Function( VaultAnswer_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case VaultAnswer_Done() when done != null:
return done(_that);case VaultAnswer_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( VaultAnswer_Done value)  done,required TResult Function( VaultAnswer_Failed value)  failed,}){
final _that = this;
switch (_that) {
case VaultAnswer_Done():
return done(_that);case VaultAnswer_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( VaultAnswer_Done value)?  done,TResult? Function( VaultAnswer_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case VaultAnswer_Done() when done != null:
return done(_that);case VaultAnswer_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String? field0)?  done,TResult Function()?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case VaultAnswer_Done() when done != null:
return done(_that.field0);case VaultAnswer_Failed() when failed != null:
return failed();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String? field0)  done,required TResult Function()  failed,}) {final _that = this;
switch (_that) {
case VaultAnswer_Done():
return done(_that.field0);case VaultAnswer_Failed():
return failed();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String? field0)?  done,TResult? Function()?  failed,}) {final _that = this;
switch (_that) {
case VaultAnswer_Done() when done != null:
return done(_that.field0);case VaultAnswer_Failed() when failed != null:
return failed();case _:
  return null;

}
}

}

/// @nodoc


class VaultAnswer_Done extends VaultAnswer {
  const VaultAnswer_Done([this.field0]): super._();
  

 final  String? field0;

/// Create a copy of VaultAnswer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$VaultAnswer_DoneCopyWith<VaultAnswer_Done> get copyWith => _$VaultAnswer_DoneCopyWithImpl<VaultAnswer_Done>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultAnswer_Done&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'VaultAnswer.done(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $VaultAnswer_DoneCopyWith<$Res> implements $VaultAnswerCopyWith<$Res> {
  factory $VaultAnswer_DoneCopyWith(VaultAnswer_Done value, $Res Function(VaultAnswer_Done) _then) = _$VaultAnswer_DoneCopyWithImpl;
@useResult
$Res call({
 String? field0
});




}
/// @nodoc
class _$VaultAnswer_DoneCopyWithImpl<$Res>
    implements $VaultAnswer_DoneCopyWith<$Res> {
  _$VaultAnswer_DoneCopyWithImpl(this._self, this._then);

  final VaultAnswer_Done _self;
  final $Res Function(VaultAnswer_Done) _then;

/// Create a copy of VaultAnswer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = freezed,}) {
  return _then(VaultAnswer_Done(
freezed == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class VaultAnswer_Failed extends VaultAnswer {
  const VaultAnswer_Failed(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is VaultAnswer_Failed);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'VaultAnswer.failed()';
}


}




// dart format on
